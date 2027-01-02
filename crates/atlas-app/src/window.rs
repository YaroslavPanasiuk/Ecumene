//! The main window.

mod game;
mod subdivisions;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use atlas_core::model::PlaceId;
use atlas_core::progress::levels;
use atlas_core::search::Found;
use atlas_core::setup::{Playable, Setup};
use atlas_core::spatial::{Areas, Hit};
use atlas_core::thing::Thing;
use gtk::{gdk, gio, glib};

use crate::game_ui;
use crate::hover_card::{HoverCard, place_of};
use crate::i18n::{tr, trf};
use crate::layers::{self, Layers, key};
use crate::learn_ui::Games;
use crate::learner::{self, Learner};
use crate::legend::Legend;
use crate::map::camera::{Covered, with_surroundings};
use crate::map::gl::Level;
use crate::map::{self, MapView};
use crate::mode_ui::Face;
use crate::pane::{self, PaneModel};
use crate::pane_view::Pane;
use crate::profiles::{self, Profile};
use crate::progress_ui::offers;
use crate::reminder;
use crate::search_ui::Search;
use crate::settings::Mode;
use crate::side::{self, Side};
use crate::sound::Player;
use crate::store::{self, Atlas, Catalogs};
use crate::timeline::Timeline;
use crate::updater::{Https, Outcome};
use crate::{about, layers_ui, mode_ui, profiles_ui, progress_ui, settings, updater};

pub struct Window {
    /// For what is done after a wait.
    me: std::rc::Weak<Self>,
    pub window: adw::ApplicationWindow,
    pub map: MapView,
    settings: gio::Settings,
    /// Has the details or the games.
    side: Rc<Side>,
    pane: Pane,
    games: Rc<Games>,
    /// Holds both, of which one is shown.
    pages: gtk::Stack,
    /// Opens the games again where they cover the map.
    games_button: gtk::Button,
    search: Rc<Search>,
    legend: Legend,
    /// Explains the colours of the map in Learn.
    progress: progress_ui::Panel,
    /// Offers games about a country that was clicked there.
    offer: progress_ui::Popover,
    /// Holds the switcher of modes. The room around that moves the window.
    handle: gtk::WindowHandle,
    /// The controls at the upper corners, except in a game.
    corners: [gtk::Box; 2],
    /// What is on the buttons for old maps and for layers.
    faces: [Face; 2],
    /// Turns old maps on and off.
    history: gtk::ToggleButton,
    /// Opens the choice of what the map shows.
    layers: gtk::MenuButton,
    card: HoverCard,
    /// Chooses the year of old maps.
    timeline: Rc<Timeline>,
    /// Counts changes of the year, so that only the last of several is loaded.
    year_steps: Cell<u32>,
    toasts: adw::ToastOverlay,
    atlas: RefCell<Option<Arc<Atlas>>>,
    /// Set while a check for updates runs.
    updating: Cell<bool>,
    /// Counts loads, so that only the latest one is shown.
    loads: Cell<u32>,
    game_bar: game_ui::Bar,
    /// How much of the map lies under the question of this game. Explanations may be higher.
    game_top: Cell<i32>,
    /// Tells about the country or subdivision that was just found.
    reminder: reminder::Card,
    /// What was just found, while it shines on the map.
    shining: Cell<Option<Thing>>,
    /// Counts what has shone, so that the time of one does not end a later one.
    shines: Cell<u32>,
    result: game_ui::Panel,
    round: RefCell<Option<game::Round>>,
    sounds: Player,
    /// Says who is playing if there are several people.
    profile: profiles_ui::Button,
    /// Whoever is playing.
    learner: RefCell<Rc<Learner>>,
    /// Counts what a game has shown, so that the end of one mistake does not skip a later one.
    game_steps: Cell<u32>,
    game_starts: game::Starts,
    /// Set when the world has to be loaded again once the game is over.
    reload_waits: Cell<bool>,
    /// Set once the units were asked to be counted.
    counting: Cell<bool>,
    /// The countries with units, once they are counted.
    counted: Cell<Option<&'static [Playable]>>,
    /// What games can ask, with the map that it was made for.
    catalogs: RefCell<Option<(std::sync::Weak<Atlas>, Rc<Catalogs>)>>,
}

/// How long a year has to stay chosen before its map is loaded.
const YEAR_WAIT: Duration = Duration::from_millis(80);

/// What the popover on the map leaves of its height, in pixels.
const POPOVER_MARGIN: i32 = 48;
const MIN_POPOVER: i32 = 120;

impl Window {
    pub fn new(app: &adw::Application, bench: bool) -> Rc<Self> {
        let this = Rc::new_cyclic(|this: &std::rc::Weak<Self>| {
            let (this, this_again, learner) = (this.clone(), this.clone(), this.clone());
            let player = this.clone();
            let this_window = this.clone();
            let search = Search::new(move |found| {
                if let Some(this) = this.upgrade() {
                    this.go_to(found);
                }
            });
            let this = this_again;
            let games = Games::new(move |choice| {
                if let Some(this) = this.upgrade() {
                    this.play(choice);
                }
            });
            let progress = progress_ui::Panel::new(move || {
                if let Some(this) = learner.upgrade() {
                    this.show_progress();
                }
            });
            let overlay = gtk::Overlay::new();
            let offer = progress_ui::Popover::new(&overlay, move |setup| {
                if let Some(this) = player.upgrade() {
                    this.play_setup(setup, true);
                }
            });
            Self::build(this_window, app, search, games, progress, (overlay, offer))
        });
        this.add_actions();
        this.connect_map();
        this.connect_game();
        glib::spawn_future_local(glib::clone!(
            #[weak]
            this,
            async move {
                this.load().await;
                if !bench {
                    this.keep_up_to_date();
                }
            }
        ));
        this
    }

    fn build(
        me: std::rc::Weak<Self>,
        app: &adw::Application,
        search: Rc<Search>,
        games: Rc<Games>,
        progress: progress_ui::Panel,
        (overlay, offer): (gtk::Overlay, progress_ui::Popover),
    ) -> Self {
        let menu = gio::Menu::new();
        let options = gio::Menu::new();
        let sounds = format!("win.{}", settings::SOUNDS);
        options.append(Some(&tr("_Game Sounds")), Some(&sounds));
        options.append(Some(&tr("_Add Profile…")), Some("win.add-profile"));
        // Translators: forgets which places the player knows and which they got wrong.
        options.append(Some(&tr("_Reset Practice Progress…")), Some("win.reset-practice"));
        menu.append_section(None, &options);
        let updates = gio::Menu::new();
        updates.append(Some(&tr("_Update Map Data Monthly")), Some("win.auto-update"));
        updates.append(Some(&tr("Check for _New Data Now")), Some("win.check-updates"));
        menu.append_section(None, &updates);
        let more = gio::Menu::new();
        more.append(Some(&tr("_About Ecumene")), Some("win.about"));
        more.append(Some(&tr("_Quit")), Some("window.close"));
        menu.append_section(None, &more);
        let menu = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text(tr("Main Menu"))
            .primary(true)
            .menu_model(&menu)
            .build();
        let settings = settings::open();
        settings::migrate(&settings);
        let learner = Learner::open(&profiles::current(&settings));
        let map = MapView::default();
        let card = HoverCard::new();
        let legend = Legend::new();
        overlay.set_child(Some(&map));
        overlay.add_overlay(&legend.root);
        overlay.add_overlay(&progress.root);
        // Translators: what the map shows, such as borders, names and rivers.
        let name = tr("Layers");
        let layers_face = Face::new("ecumene-layers-symbolic", &name);
        let layers = gtk::MenuButton::builder()
            .child(&layers_face.root)
            .tooltip_text(tr("Choose What the Map Shows"))
            .popover(&layers_ui::popover(&settings))
            .build();
        layers.update_property(&[gtk::accessible::Property::Label(&name)]);
        let (history, history_face) = mode_ui::history_button(&settings);
        let profile = profiles_ui::Button::new();
        let games_button = gtk::Button::builder()
            .label(tr("Games"))
            .visible(false)
            .css_classes(["over-map"])
            .build();
        for button in [&search.button, &layers, &menu] {
            button.add_css_class("over-map");
        }
        // Not one row, which would take the clicks between them.
        let corner = |align: gtk::Align, buttons: &[&gtk::Widget]| {
            let corner = gtk::Box::builder()
                .spacing(8)
                .halign(align)
                .valign(gtk::Align::Start)
                .margin_top(12)
                .margin_start(12)
                .margin_end(12)
                .build();
            buttons.iter().for_each(|button| corner.append(*button));
            corner
        };
        let corners = [
            corner(gtk::Align::Start, &[search.button.upcast_ref(), history.upcast_ref()]),
            corner(
                gtk::Align::End,
                &[
                    layers.upcast_ref(),
                    games_button.upcast_ref(),
                    profile.root.upcast_ref(),
                    menu.upcast_ref(),
                ],
            ),
        ];
        let switcher = mode_ui::switcher(&settings);
        switcher.add_css_class("over-map");
        switcher.set_margin_top(12);
        switcher.set_margin_bottom(12);
        switcher.set_margin_start(12);
        switcher.set_margin_end(12);
        let handle = gtk::WindowHandle::builder()
            .child(&switcher)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Start)
            .build();
        let timeline = Timeline::new(&settings);
        timeline.root.set_margin_start(12);
        timeline.root.set_margin_end(12);
        timeline.root.set_margin_bottom(12);
        overlay.add_overlay(&timeline.root);
        overlay.add_overlay(&card.root);
        let reminder = reminder::Card::new();
        overlay.add_overlay(&reminder.root);
        let result = game_ui::Panel::new();
        overlay.add_overlay(&result.root);
        let pane = Pane::new();
        let pages = gtk::Stack::builder().vhomogeneous(false).hhomogeneous(false).build();
        pages.add_child(&pane.root);
        pages.add_child(&games.root);
        let side = Side::new(&pages);
        overlay.add_overlay(&side.root);
        overlay.add_overlay(&corners[0]);
        overlay.add_overlay(&corners[1]);
        overlay.add_overlay(&handle);
        let game_bar = game_ui::Bar::new();
        overlay.add_overlay(&game_bar.quit);
        overlay.add_overlay(&game_bar.status);
        overlay.add_overlay(&game_bar.card);
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&overlay));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Ecumene")
            .default_width(1200)
            .default_height(720)
            .width_request(360)
            .height_request(300)
            .content(&toasts)
            .build();
        let narrow = adw::BreakpointCondition::parse("max-width: 720sp").expect("valid condition");
        let narrow = adw::Breakpoint::new(narrow);
        let (applied, unapplied) = (side.clone(), side.clone());
        narrow.connect_apply(move |_| applied.set_narrow(true));
        narrow.connect_unapply(move |_| unapplied.set_narrow(false));
        window.add_breakpoint(narrow);
        map.start_in(settings::projection(&settings));
        let atlas = RefCell::default();
        Self {
            me,
            window,
            map,
            settings,
            side,
            pane,
            games,
            pages,
            games_button,
            search,
            legend,
            progress,
            offer,
            handle,
            corners,
            faces: [history_face, layers_face],
            history,
            layers,
            card,
            timeline,
            year_steps: Default::default(),
            toasts,
            atlas,
            updating: Default::default(),
            loads: Default::default(),
            game_bar,
            game_top: Default::default(),
            reminder,
            shining: Default::default(),
            shines: Default::default(),
            result,
            round: Default::default(),
            sounds: Default::default(),
            profile,
            learner: RefCell::new(Rc::new(learner)),
            game_steps: Default::default(),
            game_starts: Default::default(),
            reload_waits: Default::default(),
            counting: Default::default(),
            counted: Default::default(),
            catalogs: Default::default(),
        }
    }

    fn add_actions(self: &Rc<Self>) {
        let action = |name: &str, run: fn(&Rc<Self>)| {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_, _| run(&this)
            ));
            self.window.add_action(&action);
        };
        action("search", |this| this.search.button.popup());
        action("about", |this| about::present(&this.window, this.atlas.borrow().as_deref()));
        action("layers", |this| this.layers.popup());
        action("history", |this| this.history.set_active(!this.history.is_active()));
        action("check-updates", |this| this.check(true));
        action("reset-practice", |this| this.reset_practice());
        action("add-profile", |this| {
            this.call_off_loading();
            let added = glib::clone!(
                #[weak]
                this,
                move |id: String| this.switch_profile(&id)
            );
            profiles_ui::present_add(&this.window, &this.settings, added);
        });
        action("manage-profiles", |this| {
            this.call_off_loading();
            let renamed = glib::clone!(
                #[weak]
                this,
                move || this.arrange()
            );
            let deleted = glib::clone!(
                #[weak]
                this,
                move |id: &str| this.delete_profile(id)
            );
            profiles_ui::present_manage(&this.window, &this.settings, renamed, deleted);
        });
        let id = self.learner().id.to_variant();
        let profile =
            gio::SimpleAction::new_stateful("profile", Some(glib::VariantTy::STRING), &id);
        profile.connect_activate(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_, id| {
                if let Some(id) = id.and_then(|id| id.str()) {
                    this.switch_profile(id);
                }
            }
        ));
        self.window.add_action(&profile);
        let mode = gio::SimpleAction::new("mode", Some(glib::VariantTy::STRING));
        let settings = self.settings.clone();
        mode.connect_activate(move |_, id| {
            if let Some(mode) = id.and_then(|id| Mode::from_id(id.str()?)) {
                settings::set_mode(&settings, mode);
            }
        });
        self.window.add_action(&mode);
        self.window.add_action(&self.settings.create_action("auto-update"));
        self.window.add_action(&self.settings.create_action(settings::SOUNDS));
        self.settings.connect_changed(
            None,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_, key| {
                    if key.starts_with("show-") {
                        this.show_layers();
                    }
                }
            ),
        );
        self.show_layers();
        self.show_side();
        for key in [settings::MODE, settings::HISTORY] {
            self.settings.connect_changed(
                Some(key),
                glib::clone!(
                    #[weak(rename_to = this)]
                    self,
                    move |_, _| {
                        this.call_off_game();
                        this.show_side();
                    }
                ),
            );
        }
        self.settings.connect_changed(
            Some(settings::YEAR),
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_, _| this.load_year_soon()
            ),
        );
        for key in [settings::PROJECTION, settings::MODE, settings::HISTORY, settings::LIST] {
            self.settings.connect_changed(
                Some(key),
                glib::clone!(
                    #[weak(rename_to = this)]
                    self,
                    move |_, _| {
                        this.show_layers(); // What surrounds the map changes at once.
                        glib::spawn_future_local(async move { this.load().await });
                    }
                ),
            );
        }

        // The popover scrolls if it would be higher than the map.
        let content = self.layers.popover().and_then(|popover| popover.child());
        if let Some(content) = content.and_downcast::<gtk::ScrolledWindow>() {
            let map = self.map.downgrade();
            self.layers.set_create_popup_func(move |_| {
                let height = map.upgrade().map_or(0, |map| map.height());
                content.set_max_content_height((height - POPOVER_MARGIN).max(MIN_POPOVER));
            });
        }

        self.pane.close.connect_clicked(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| {
                this.close();
                this.map.grab_focus();
            }
        ));
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                if key != gdk::Key::Escape {
                    return glib::Propagation::Proceed;
                }
                this.close();
                this.map.grab_focus();
                glib::Propagation::Stop
            }
        ));
        self.pane.root.add_controller(keys);
        self.games.close.connect_clicked(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| this.hide_games()
        ));
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                if key != gdk::Key::Escape || !this.side.is_narrow() || !this.is_learning() {
                    return glib::Propagation::Proceed;
                }
                this.hide_games();
                glib::Propagation::Stop
            }
        ));
        self.games.root.add_controller(keys);
        self.games_button.connect_clicked(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| {
                this.side.set_open(true);
                this.games.focus();
            }
        ));
        self.side.connect_narrowed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move || {
                this.follow_width();
                // Where there is room, the games are always there.
                if this.is_learning() && !this.side.is_narrow() {
                    this.side.set_open(true);
                }
                this.arrange();
            }
        ));
        self.side.connect_opened(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move || {
                this.arrange();
                if !this.side.is_open() {
                    this.map.select(None);
                    // Another map also closes the pane, while what chose it stays in use.
                    let focus = gtk::prelude::GtkWindowExt::focus(&this.window);
                    if focus.is_none_or(|focus| focus.is_ancestor(&this.pages)) {
                        this.map.grab_focus();
                    }
                }
            }
        ));
        self.map.connect_local(
            "resized",
            false,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                #[upgrade_or]
                None,
                move |_| {
                    this.clear_map();
                    None
                }
            ),
        );
    }

    /// Loads the chosen year unless another one is chosen right after it, as when a key is held down.
    fn load_year_soon(self: &Rc<Self>) {
        let step = self.year_steps.get().wrapping_add(1);
        self.year_steps.set(step);
        glib::timeout_add_local_once(
            YEAR_WAIT,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                move || {
                    // Also if the map shows this year, as another one can still be on its way.
                    if this.year_steps.get() == step && settings::is_history(&this.settings) {
                        glib::spawn_future_local(async move { this.load().await });
                    }
                }
            ),
        );
    }

    /// Forgets what the player knows, if they are sure.
    fn reset_practice(self: &Rc<Self>) {
        let (profiles, id) = (profiles::list(&self.settings), self.learner().id.clone());
        let body = match profiles.iter().find(|profile| profile.id == id) {
            // Translators: {} is the name of a person.
            Some(Profile { name, .. }) if profiles.len() > 1 => {
                trf("Mistakes and what {} knows will be forgotten. Best scores stay.", &[name])
            }
            _ => tr("Your mistakes and what you know will be forgotten. Best scores stay."),
        };
        let dialog = adw::AlertDialog::new(Some(&tr("Reset Practice Progress?")), Some(&body));
        dialog.add_responses(&[("cancel", &tr("_Cancel")), ("reset", &tr("_Reset"))]);
        dialog.set_response_appearance("reset", adw::ResponseAppearance::Destructive);
        dialog.connect_response(
            Some("reset"),
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_, _| this.forget_practice()
            ),
        );
        dialog.present(Some(&self.window));
    }

    fn forget_practice(&self) {
        self.learner().notebook.reset();
        self.arrange();
    }

    /// Lets no game start that is still loading, as it would be played by someone else.
    fn call_off_loading(self: &Rc<Self>) {
        if self.games.root.is_sensitive() {
            return;
        }
        self.call_off_game();
        // The game may have taken the place of another map that was wanted.
        let this = self.clone();
        glib::spawn_future_local(async move { this.load().await });
    }

    /// Lets someone else play, except during a game, whose score would go to the wrong person.
    fn switch_profile(self: &Rc<Self>, id: &str) {
        if self.is_playing() || self.learner().id == id {
            return;
        }
        self.call_off_loading();
        profiles::select(&self.settings, id);
        self.learner.replace(Rc::new(Learner::open(id)));
        self.offer.root.popdown();
        self.card.reset();
        let action = self.window.lookup_action("profile");
        if let Some(action) = action.and_downcast::<gio::SimpleAction>() {
            action.set_state(&id.to_variant());
        }
        self.arrange();
    }

    /// Deletes a profile with everything in it, unless it is the last one.
    fn delete_profile(self: &Rc<Self>, id: &str) {
        if self.is_playing() || !profiles::remove(&self.settings, id) {
            return;
        }
        // Before anything is erased, so that nothing is saved there again.
        self.switch_profile(&profiles::current(&self.settings));
        learner::erase(id);
        self.arrange();
    }

    /// What belongs to whoever is playing.
    fn learner(&self) -> Rc<Learner> {
        self.learner.borrow().clone()
    }

    fn show_layers(&self) {
        let layers = Layers::read(&self.settings);
        let layers = if self.is_learning() { layers.learning() } else { layers };
        let had_unit = self.map.selected_unit().is_some();
        self.map.set_layers(layers);
        if had_unit && self.map.selected_unit().is_none() {
            self.close();
        }
        let atlas = self.atlas.borrow();
        let any = atlas.as_ref().is_some_and(|a| !a.world.conflicts.is_empty());
        let shown = atlas.as_ref().and_then(|a| a.year());
        let game = self.is_playing();
        let is_history = settings::is_history(&self.settings);
        self.timeline.root.set_visible(is_history && !game);
        self.legend.explain(Areas {
            conflicts: layers.areas.conflicts && any && !game,
            disputes: layers.areas.disputes && !game && shown.is_none(),
        });
        drop(atlas);
        self.arrange();
    }

    /// Whether the games are offered, which they are not during one.
    fn is_learning(&self) -> bool {
        settings::mode(&self.settings) == Mode::Learn && !self.is_playing()
    }

    /// Shows only what means something in this mode, and what there is to play.
    fn arrange(&self) {
        let is_learning = self.is_learning();
        let has_tools = !is_learning && !self.is_playing();
        if !has_tools {
            self.layers.popdown();
            self.search.button.popdown();
        }
        self.layers.set_visible(has_tools);
        self.history.set_visible(has_tools);
        self.search.button.set_visible(has_tools);
        self.enable(&["layers", "search"], has_tools);
        self.enable(&["history"], has_tools && self.history.is_sensitive());
        self.games_button.set_visible(is_learning && !self.side.is_open());
        self.games.close.set_visible(self.side.is_narrow());
        let profiles = profiles::list(&self.settings);
        self.profile.update(&profiles, &self.learner().id);
        self.profile.root.set_visible(is_learning && profiles.len() > 1);
        if let Some(atlas) = self.atlas.borrow().as_ref().filter(|_| is_learning) {
            if settings::played(&self.learner().settings).iter().any(Setup::has_units) {
                self.count_units();
            }
            let learner = self.learner();
            self.games.update(
                &self.catalogs(atlas),
                &learner.settings,
                &learner.notebook.progress(),
            );
        }
        self.show_progress();
        self.clear_map();
    }

    /// What games can ask, with the units once they are counted.
    fn catalogs(&self, atlas: &Arc<Atlas>) -> Rc<Catalogs> {
        let map = Arc::downgrade(atlas);
        let mut kept = self.catalogs.borrow_mut();
        if let Some((_, catalogs)) = kept.as_ref().filter(|(of, _)| of.ptr_eq(&map)) {
            return catalogs.clone();
        }
        let catalogs = atlas.catalogs.clone();
        let catalogs = Rc::new(match self.counted.get() {
            Some(countries) => catalogs.with_units(countries),
            None => catalogs,
        });
        *kept = Some((map, catalogs.clone()));
        catalogs
    }

    /// Counts the units, unless that was asked before, and then shows the games about them.
    fn count_units(&self) {
        if !self.counting.replace(true) {
            glib::spawn_future_local(self.counted_units());
        }
    }

    /// Waits until the units are counted or cannot be. Nothing if the window is gone by then.
    fn counted_units(&self) -> impl Future<Output = Option<Rc<Self>>> + use<> {
        let this = self.me.clone();
        async move {
            let countries = store::playable().await;
            let this = this.upgrade()?;
            if countries.is_some() && this.counted.get().is_none() {
                this.counted.set(countries);
                this.catalogs.take();
                this.arrange();
            }
            Some(this)
        }
    }

    /// Finds room for the side, and tells the map what lies over it, so that the world stays clear of that.
    fn clear_map(&self) {
        let (width, height) = (self.map.width(), self.map.height());
        if width == 0 {
            return;
        }
        if self.is_playing() {
            // The result takes the place of the question, and must not hide the answer that it speaks of.
            if self.explains_loss() {
                return self.map.set_covered(self.covered_by_result());
            }
            let top = self.game_top.get() as f32;
            return self.map.set_covered(Covered { top, ..Default::default() });
        }
        // With its margins, but only while it is there.
        let height_of = |of: &gtk::Widget| match of.get_visible() {
            true => of.measure(gtk::Orientation::Vertical, width).1,
            false => 0,
        };
        let is_narrow = self.side.is_narrow();
        let top =
            height_of(self.corners[0].upcast_ref()).max(height_of(self.corners[1].upcast_ref()));
        // The switcher has its margin on both sides.
        let dock = if is_narrow { height_of(self.handle.upcast_ref()) } else { side::MARGIN };
        self.timeline.root.set_margin_bottom(dock);
        self.timeline.fit(width - 2 * side::MARGIN);
        let is_timed = self.timeline.root.get_visible();
        let timeline = height_of(self.timeline.root.upcast_ref()).max(dock);
        let above = if is_timed { timeline + side::MARGIN } else { dock };
        let corners: [&gtk::Widget; 2] =
            [self.legend.root.upcast_ref(), self.progress.root.upcast_ref()];
        corners.into_iter().for_each(|corner| corner.set_margin_bottom(above));
        let bottom = corners.into_iter().map(height_of).max().unwrap_or(0).max(timeline);

        self.side.root.set_margin_top(top + side::MARGIN);
        self.side.root.set_margin_bottom(if is_narrow { dock } else { above });
        let is_beside = self.side.is_open() && !is_narrow;
        self.map.set_covered(Covered {
            top: (top + side::MARGIN) as f32,
            right: if is_beside { (side::WIDTH + 2 * side::MARGIN) as f32 } else { 0.0 },
            // In very low windows, some of the map stays free.
            bottom: ((bottom + side::MARGIN) as f32).min(height as f32 / 2.0),
            left: 0.0,
        });
    }

    /// Arranges the controls for a narrow or a wide window.
    fn follow_width(self: &Rc<Self>) {
        let is_narrow = self.side.is_narrow();
        self.handle.set_valign(if is_narrow { gtk::Align::End } else { gtk::Align::Start });
        self.faces.iter().for_each(|face| face.set_narrow(is_narrow));
        self.profile.set_narrow(is_narrow);
        self.game_bar.set_narrow(is_narrow);
        self.fit_question();
    }

    /// Colours the map in Learn by what the player knows. An earlier map or that of a game may still be there for
    /// a moment.
    fn show_progress(&self) {
        let atlas = self.atlas.borrow();
        let atlas = atlas.as_deref().filter(|a| self.is_learning() && a.is_today());
        let topic = self.progress.topic();
        let levels = atlas.map(|a| levels(&a.world, topic, &self.learner().notebook.progress()));
        self.progress.show(levels.as_deref());
        if *self.map.progress() != levels {
            self.map.set_progress(levels);
            self.card.reset();
        }
    }

    fn enable(&self, actions: &[&str], is_enabled: bool) {
        for name in actions {
            let action = self.window.lookup_action(name);
            if let Some(action) = action.and_downcast::<gio::SimpleAction>() {
                action.set_enabled(is_enabled);
            }
        }
    }

    /// Shows the games in Learn, and nothing beside the map elsewhere until something is selected.
    fn show_side(&self) {
        self.map.select(None);
        self.offer.root.popdown();
        if self.is_learning() {
            self.pages.set_visible_child(&self.games.root);
            self.map.set_spotlight(None); // No natural places there.
        }
        self.side.set_open(self.is_learning());
    }

    /// Shows the map that the games cover in narrow windows.
    fn hide_games(&self) {
        self.side.set_open(false);
        self.games_button.grab_focus();
    }

    /// Selects something and tells about it.
    fn select(self: &Rc<Self>, hit: Hit) {
        let Some(atlas) = self.atlas.borrow().clone() else { return };
        self.map.select(Some(hit));
        let flag = place_of(&atlas.world, &hit).and_then(|place| place.shown_flag());
        self.show_details(pane::rows(&atlas.world, &hit, map::now()), flag);
    }

    /// Opens the pane with the details of what was selected.
    fn show_details(self: &Rc<Self>, model: PaneModel, flag: Option<&[u8]>) {
        let this = Rc::downgrade(self);
        let follow = Rc::new(move |target| {
            if let Some(this) = this.upgrade() {
                this.open_target(target);
            }
        });
        self.pane.show(model, flag, follow);
        self.pages.set_visible_child(&self.pane.root);
        self.side.set_open(true);
        // The games are hidden now, and so is the map in narrow windows.
        let focus = gtk::prelude::GtkWindowExt::focus(&self.window);
        if self.side.is_narrow() || focus.is_some_and(|f| f.is_ancestor(&self.games.root)) {
            self.pane.close.grab_focus();
        }
    }

    /// Brings a search result into view.
    fn go_to(self: &Rc<Self>, found: Found) {
        let Some(atlas) = self.atlas.borrow().clone() else { return };
        let w = &atlas.world;
        match found {
            Found::Place(id) => self.open(Hit::Place(id)),
            Found::Dispute(id) => {
                let under = w.disputes[id.index()].places.first().copied();
                self.open(Hit::Dispute { id, under });
            }
            Found::Feature(id) => {
                let feature = &w.features[id.index()];
                self.close();
                self.turn_on(key(feature.kind.layer()));
                self.map.set_spotlight(Some(id));
                self.map.grab_focus();
                self.map.fly_to(with_surroundings(feature.bbox));
            }
        }
    }

    fn turn_on(&self, layer: &str) {
        if let Err(error) = self.settings.set_boolean(layer, true) {
            glib::g_warning!("ecumene", "cannot change {layer}: {error}");
        }
    }

    /// Selects something and brings it into view.
    fn open(self: &Rc<Self>, hit: Hit) {
        if matches!(hit, Hit::Dispute { .. }) {
            self.turn_on(layers::BORDERS);
            self.turn_on(layers::DISPUTES);
        }
        self.select(hit);
        self.map.grab_focus(); // For the arrow keys and Escape.
        if let Some(atlas) = self.atlas.borrow().as_deref() {
            let w = &atlas.world;
            self.map.fly_to(match hit {
                Hit::Place(id) => w.places[id.index()].shape.main_part(),
                Hit::Dispute { id, .. } => w.disputes[id.index()].shape.bbox,
                Hit::Control { conflict, area, .. } => {
                    w.conflicts[conflict.index()].areas[area].bands[1].bbox
                }
            });
        }
    }

    /// Closes the details. The games stay.
    fn close(&self) {
        if !self.is_learning() {
            self.side.set_open(false);
        }
    }

    /// Offers games about the continents of a country, on the topic of the colours.
    fn offer_games(&self, id: PlaceId) {
        let atlas = self.atlas.borrow();
        let atlas = atlas.as_deref().filter(|atlas| atlas.is_today());
        let (Some(atlas), Some(levels)) = (atlas, &*self.map.progress()) else { return };
        let (width, height) = self.map.size();
        let at = self.map.pointer().unwrap_or((width / 2.0, height / 2.0));
        let (place, topic) = (&atlas.world.places[id.index()], self.progress.topic());
        let offers = offers(atlas.catalogs.of_year(None), &place.key, topic, atlas.list);
        self.card.reset();
        self.offer.present(at, &place.name, topic, levels[id.index()], offers);
    }

    /// Tells about what was clicked. In Learn the games have the place of the details.
    fn click(self: &Rc<Self>, hit: Option<Hit>) {
        match hit {
            Some(Hit::Place(id)) if self.is_learning() => self.offer_games(id),
            _ if self.is_learning() => {}
            Some(hit) => self.select(hit),
            None => self.close(),
        }
    }

    fn connect_map(self: &Rc<Self>) {
        // GTK would give the focus to the first game, which Enter would then start.
        self.offer.root.connect_closed(glib::clone!(
            #[weak(rename_to = map)]
            self.map,
            move |_| {
                // Only once GTK has moved the focus itself.
                glib::idle_add_local_once(move || {
                    map.grab_focus();
                });
            }
        ));
        self.map.connect_local(
            "hovered",
            false,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                #[upgrade_or]
                None,
                move |_| {
                    // The offer already tells about what was clicked.
                    let atlas = this.atlas.borrow();
                    if let Some(atlas) = atlas.as_deref().filter(|_| !this.offer.root.is_visible())
                    {
                        this.card.follow(&this.map, &atlas.world);
                    }
                    None
                }
            ),
        );
        self.map.connect_local(
            "activated",
            false,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                #[upgrade_or]
                None,
                move |_| {
                    if this.is_playing() {
                        this.click_in_game();
                        return None;
                    }
                    match this.map.activated_unit() {
                        Some(unit) => this.select_unit(unit),
                        None => this.click(this.map.activated()),
                    }
                    None
                }
            ),
        );
        self.map.connect_local(
            "dismissed",
            false,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                #[upgrade_or]
                None,
                move |_| {
                    this.close();
                    None
                }
            ),
        );
    }

    fn show(self: &Rc<Self>, atlas: Arc<Atlas>, first: Option<(usize, Level)>) {
        self.games.set_ready(true);
        self.card.reset();
        self.offer.root.popdown();
        let unit = self.known_unit();
        let selected = self.map.selected().filter(|_| self.side.is_open());
        // While the old world is still here: this moves the map, which then announces what is under the pointer by
        // its old number.
        self.close();
        self.card.reset();
        // Stored before the map has it, because the map announces what is under the pointer straight away.
        let old = self.atlas.replace(Some(atlas.clone()));
        let selected = selected.and_then(|hit| {
            let old = old?;
            if old.year() == atlas.year() {
                return store::same_in(hit, &old.world, &atlas.world);
            }
            // Between two years only states go on, and nothing does between today and another year.
            let Hit::Place(id) = hit else { return None };
            store::same_state(id, &old.world, &atlas.world).map(Hit::Place)
        });
        // Before anything else that makes the map look under the pointer, which still sees the old
        // world until now.
        self.map.set_atlas(atlas.clone(), first);
        self.search.set_atlas(atlas);
        self.show_layers();
        if let Some(hit) = selected {
            self.select(hit);
        }
        if let Some(unit) = unit {
            self.restore_unit(unit);
        }
    }

    /// Shows the world that is already open in another projection.
    fn show_projected(self: &Rc<Self>, atlas: Arc<Atlas>, first: Option<(usize, Level)>) {
        self.card.reset();
        let old = self.atlas.replace(Some(atlas.clone()));
        if old.is_none_or(|old| old.projection != atlas.projection) {
            self.offer.root.popdown(); // What it points at has moved.
        }
        // Places and units keep their numbers.
        let (selected, unit) = (self.map.selected(), self.map.selected_unit());
        self.map.set_atlas(atlas.clone(), first);
        match unit {
            Some(unit) => self.map.select_unit(Some(unit)),
            None => self.map.select(selected),
        }
        self.search.set_atlas(atlas);
        self.show_progress();
    }

    /// Reads the world on a worker thread, so that the window appears at once. The file is read again for
    /// each projection, so that only one has to be kept in memory. Waits for the end of a game.
    async fn load(self: &Rc<Self>) {
        if self.is_playing() {
            self.reload_waits.set(true);
            return;
        }
        let number = self.loads.get().wrapping_add(1);
        self.loads.set(number);
        let projection = settings::projection(&self.settings);
        let list = settings::list(&self.settings);
        let year = settings::year(&self.settings);
        let shown = self.atlas.borrow().clone();
        // The old map stays until there is something to put in its place.
        let lod = shown.is_some().then(|| self.map.camera_in(projection).lod());
        let work = move || {
            let (atlas, problem) = match store::load(projection, list, year) {
                Err(error) if year.is_some() => (store::load(projection, list, None)?, Some(error)),
                atlas => (atlas?, None),
            };
            let first = lod.map(|lod| (lod, Level::build(&atlas.world, lod, map::now())));
            anyhow::Ok((atlas, first, problem))
        };
        let result = gio::spawn_blocking(work).await;
        if self.loads.get() != number {
            return;
        }
        if self.is_playing() {
            self.reload_waits.set(true);
            return;
        }
        match result {
            Ok(Ok((atlas, first, problem))) => {
                let is_same = |old: &Arc<Atlas>| {
                    old.world.data_version == atlas.world.data_version
                        && old.shown() == atlas.shown()
                };
                if shown.as_ref().is_some_and(is_same) {
                    self.show_projected(Arc::new(atlas), first);
                } else {
                    self.show(Arc::new(atlas), first);
                }
                if let Some(error) = problem {
                    glib::g_warning!("ecumene", "cannot open an old map: {error:#}");
                    self.toasts.add_toast(adw::Toast::new(&tr("This map could not be opened")));
                    settings::set_history(&self.settings, false);
                }
            }
            Ok(Err(error)) => glib::g_critical!("ecumene", "cannot load the world: {error:#}"),
            Err(_) => glib::g_critical!("ecumene", "loading the world failed unexpectedly"),
        }
    }

    /// Checks for new data when that is due, now and for as long as the window is open.
    fn keep_up_to_date(self: &Rc<Self>) {
        self.check_if_due();
        glib::timeout_add_seconds_local(
            6 * 3600,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    this.check_if_due();
                    glib::ControlFlow::Continue
                }
            ),
        );
    }

    fn check_if_due(self: &Rc<Self>) {
        if self.is_playing() {
            return;
        }
        let auto = self.settings.boolean("auto-update");
        let last = self.settings.int64("last-check");
        let metered = gio::NetworkMonitor::default().is_network_metered();
        if updater::should_check(map::now(), last, auto, metered) {
            self.check(false);
        }
    }

    /// Looks for new data in the background. Only speaks up about it if `asked` to.
    fn check(self: &Rc<Self>, asked: bool) {
        let Some(version) = self.atlas.borrow().as_ref().map(|a| a.world.data_version.clone())
        else {
            return;
        };
        if self.updating.replace(true) {
            return;
        }
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = this)]
            self,
            async move {
                let projection = settings::projection(&this.settings);
                let list = settings::list(&this.settings);
                let work = move || {
                    let bundled = store::bundled();
                    let outcome = updater::update(&Https, &version, &updater::data_dir(), &bundled);
                    match outcome {
                        Outcome::Updated(world) => {
                            let world = store::with_play(*world, &bundled);
                            Ok(Atlas::of_today(world, projection, list))
                        }
                        other => Err(other),
                    }
                };
                let result = gio::spawn_blocking(work).await;
                this.updating.set(false);
                let result = result.unwrap_or_else(|_| Err(Outcome::Failed("a crash".into())));
                this.finish_check(result, asked);
            }
        ));
    }

    fn finish_check(self: &Rc<Self>, result: Result<Atlas, Outcome>, asked: bool) {
        let checked = !matches!(result, Err(Outcome::Failed(_)));
        if checked && let Err(error) = self.settings.set_int64("last-check", map::now()) {
            glib::g_warning!("ecumene", "cannot save settings: {error}");
        }
        let (message, always) = match result {
            Ok(atlas) => {
                if self.is_playing() {
                    self.reload_waits.set(true); // The new data is on disk by now.
                } else if atlas.projection == settings::projection(&self.settings)
                    && atlas.list == settings::list(&self.settings)
                    && settings::year(&self.settings).is_none()
                {
                    self.loads.set(self.loads.get().wrapping_add(1)); // Any other load is out of date.
                    self.show(Arc::new(atlas), None);
                } else {
                    // Another projection, list or an old map is chosen. The new data is on disk by now.
                    glib::spawn_future_local(glib::clone!(
                        #[strong(rename_to = this)]
                        self,
                        async move { this.load().await }
                    ));
                }
                (tr("The map data has been updated"), false)
            }
            Err(Outcome::NeedsNewApp) => {
                (tr("New map data needs a newer version of Ecumene"), true)
            }
            Err(Outcome::Failed(why)) => {
                glib::g_message!("ecumene", "no update: {why}");
                (tr("Could not check for new map data"), false)
            }
            Err(_) => (tr("The map data is up to date"), false),
        };
        if asked || always {
            self.toasts.add_toast(adw::Toast::new(&message));
        }
    }
}
