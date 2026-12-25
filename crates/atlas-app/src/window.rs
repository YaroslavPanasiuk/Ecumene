//! The main window.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use atlas_core::spatial::Hit;
use gtk::{gdk, gio, glib};

use crate::hover_card::HoverCard;
use crate::i18n::tr;
use crate::legend::Legend;
use crate::map::{self, MapView};
use crate::pane_view::Pane;
use crate::search_ui::Search;
use crate::store::{self, Atlas};
use crate::updater::{Https, Outcome};
use crate::{about, settings, updater};

pub struct Window {
    pub window: adw::ApplicationWindow,
    pub map: MapView,
    settings: gio::Settings,
    split: adw::OverlaySplitView,
    pane: Pane,
    search: Rc<Search>,
    legend: Legend,
    card: HoverCard,
    toasts: adw::ToastOverlay,
    atlas: RefCell<Option<Arc<Atlas>>>,
    /// Set while a check for updates runs.
    updating: Cell<bool>,
}

impl Window {
    pub fn new(app: &adw::Application, bench: bool) -> Rc<Self> {
        let this = Rc::new_cyclic(|this: &std::rc::Weak<Self>| {
            let this = this.clone();
            let search = Search::new(move |hit| {
                if let Some(this) = this.upgrade() {
                    this.open(hit);
                }
            });
            Self::build(app, search)
        });
        this.add_actions();
        this.connect_map();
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

    fn build(app: &adw::Application, search: Rc<Search>) -> Self {
        let menu = gio::Menu::new();
        let options = gio::Menu::new();
        options.append(Some(&tr("Show _Conflict Areas")), Some("win.show-conflicts"));
        menu.append_section(None, &options);
        let updates = gio::Menu::new();
        updates.append(Some(&tr("_Update Map Data Monthly")), Some("win.auto-update"));
        updates.append(Some(&tr("Check for _New Data Now")), Some("win.check-updates"));
        menu.append_section(None, &updates);
        let more = gio::Menu::new();
        more.append(Some(&tr("_About Ecumene")), Some("win.about"));
        menu.append_section(None, &more);
        let menu = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text(tr("Main Menu"))
            .primary(true)
            .menu_model(&menu)
            .build();
        let header = adw::HeaderBar::new();
        header.pack_start(&search.button);
        header.pack_end(&menu);

        let map = MapView::default();
        let card = HoverCard::new();
        let legend = Legend::new();
        let overlay = gtk::Overlay::builder().child(&map).build();
        overlay.add_overlay(&legend.root);
        overlay.add_overlay(&card.root);
        let pane = Pane::new();
        let split = adw::OverlaySplitView::builder()
            .content(&overlay)
            .sidebar(&pane.root)
            .sidebar_position(gtk::PackType::End)
            .show_sidebar(false)
            .min_sidebar_width(300.0)
            .max_sidebar_width(360.0)
            .build();
        let view = adw::ToolbarView::builder().content(&split).build();
        view.add_top_bar(&header);
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&view));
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
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        window.add_breakpoint(narrow);
        let settings = settings::open();
        let atlas = RefCell::default();
        Self {
            window,
            map,
            settings,
            split,
            pane,
            search,
            legend,
            card,
            toasts,
            atlas,
            updating: Default::default(),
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
        action("check-updates", |this| this.check(true));
        self.window.add_action(&self.settings.create_action("auto-update"));
        self.window.add_action(&self.settings.create_action("show-conflicts"));
        self.settings.connect_changed(
            Some("show-conflicts"),
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_, _| this.show_conflicts()
            ),
        );
        self.show_conflicts();

        self.pane.close.connect_clicked(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| this.close()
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
                glib::Propagation::Stop
            }
        ));
        self.pane.root.add_controller(keys);
        // In narrow windows a click beside the pane also closes it.
        self.split.connect_show_sidebar_notify(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |split| {
                if !split.shows_sidebar() {
                    this.map.select(None);
                    this.map.grab_focus();
                }
            }
        ));
    }

    fn show_conflicts(&self) {
        let on = self.settings.boolean("show-conflicts");
        self.map.set_show_conflicts(on);
        let any = self.atlas.borrow().as_ref().is_some_and(|a| !a.world.conflicts.is_empty());
        self.legend.conflict.set_visible(on && any);
    }

    /// Selects something and tells about it.
    fn select(self: &Rc<Self>, hit: Hit) {
        let Some(atlas) = self.atlas.borrow().clone() else { return };
        let this = Rc::downgrade(self);
        let follow = Rc::new(move |hit| {
            if let Some(this) = this.upgrade() {
                this.open(hit);
            }
        });
        self.map.select(Some(hit));
        self.pane.show(&atlas.world, &hit, follow);
        self.split.set_show_sidebar(true);
    }

    /// Selects something and brings it into view.
    fn open(self: &Rc<Self>, hit: Hit) {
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

    fn close(&self) {
        self.split.set_show_sidebar(false);
    }

    fn connect_map(self: &Rc<Self>) {
        self.map.connect_local(
            "hovered",
            false,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                #[upgrade_or]
                None,
                move |_| {
                    if let Some(atlas) = this.atlas.borrow().as_deref() {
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
                    match this.map.activated() {
                        Some(hit) => this.select(hit),
                        None => this.close(),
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

    fn show(self: &Rc<Self>, atlas: Arc<Atlas>) {
        self.card.reset();
        // Stored first, because the map announces what is under the pointer straight away.
        let old = self.atlas.replace(Some(atlas.clone()));
        let selected = self.map.selected().filter(|_| self.split.shows_sidebar());
        let selected = selected.and_then(|hit| store::same_in(hit, &old?.world, &atlas.world));
        self.close();
        // Before anything else that makes the map look under the pointer, which still sees the old
        // world until now.
        self.map.set_atlas(atlas.clone());
        self.search.set_atlas(atlas);
        self.show_conflicts();
        if let Some(hit) = selected {
            self.select(hit);
        }
    }

    /// Reads the world on a worker thread, so that the window appears at once.
    async fn load(self: &Rc<Self>) {
        match gio::spawn_blocking(store::load).await {
            Ok(Ok(atlas)) => self.show(Arc::new(atlas)),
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
                let work = move || {
                    let outcome = updater::update(&Https, &version, &updater::data_dir());
                    match outcome {
                        Outcome::Updated(world) => Ok(Atlas::new(*world)),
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
                self.show(Arc::new(atlas));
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
