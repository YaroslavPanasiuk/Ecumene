//! Playing in the main window.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use atlas_core::continents::view_box;
use atlas_core::game::{Game, Mark, Verdict};
use atlas_core::geography::FeatureId;
use atlas_core::lists::CountryList;
use atlas_core::model::World;
use atlas_core::setup::{Setup, Topic};
use atlas_core::thing::Thing;
use atlas_core::timing::Score;
use gtk::{gio, glib};

use super::Window;
use crate::game_menu;
use crate::game_ui::Ending;
use crate::i18n::tr;
use crate::map::camera::Camera;
use crate::map::camera::with_surroundings;
use crate::map::gl::Level;
use crate::map::{self, Look};
use crate::settings;
use crate::store::{self, Atlas, Known};

/// A game from its start until its result is closed.
pub(super) struct Round {
    game: Game,
    setup: Setup,
    key: String,
    best_before: Score,
    /// What was shown before, to return to.
    before: (Camera, Option<Known>),
}

/// Tells whether a game whose world has been loaded is still wanted.
#[derive(Default)]
pub(super) struct Starts(Cell<u32>);

impl Starts {
    fn begin(&self) -> u32 {
        self.cancel();
        self.0.get()
    }

    /// No game that is still loading will start.
    fn cancel(&self) {
        self.0.set(self.0.get().wrapping_add(1));
    }

    fn is_wanted(&self, start: u32) -> bool {
        self.0.get() == start
    }
}

/// Whether another map has to be loaded, by the year and list of what is shown and what is wanted. The list
/// does not matter for an earlier year.
fn needs_reload(shown: (Option<i32>, CountryList), wanted: (Option<i32>, CountryList)) -> bool {
    shown.0 != wanted.0 || (wanted.0.is_none() && shown.1 != wanted.1)
}

/// A world to show, and its level of detail to draw at once.
type Shown = (Arc<Atlas>, Option<(usize, Level)>);

/// How long a right answer shines if its place does not turn gray.
const FLASH: Duration = Duration::from_millis(500);

fn name(world: &World, thing: Thing) -> &str {
    match thing {
        Thing::Place(id) => &world.places[id.index()].name,
        Thing::Feature(id) => &world.features[id.index()].name,
    }
}

impl Window {
    pub(super) fn connect_game(self: &Rc<Self>) {
        let on_click = |button: &gtk::Button, run: fn(&Rc<Self>)| {
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_| run(&this)
            ));
        };
        on_click(&self.play, Self::choose_game);
        on_click(&self.game_bar.quit, |this| this.leave_game());
        on_click(&self.result.again, |this| {
            let setup = this.round.borrow().as_ref().map(|r| r.setup.clone());
            if let Some(setup) = setup {
                this.start_game(setup);
            }
        });
        on_click(&self.result.change, Self::choose_game);
        on_click(&self.result.close, |this| this.leave_game());
    }

    /// Whether a game is on or its result is shown. The world must not change meanwhile, as places are
    /// known by their numbers.
    pub(super) fn is_playing(&self) -> bool {
        self.round.borrow().is_some()
    }

    fn choose_game(self: &Rc<Self>) {
        let Some(atlas) = self.atlas.borrow().clone() else { return };
        let start = glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |setup| this.start_game(setup)
        );
        game_menu::present(&self.window, atlas.catalogs.clone(), &self.settings, start);
    }

    /// Starts a game, first loading the world of its year or with its list of countries, unless that is shown
    /// already. The map stays as it is until then.
    fn start_game(self: &Rc<Self>, setup: Setup) {
        let Some(shown) = self.atlas.borrow().clone() else { return };
        let start = self.game_starts.begin();
        if shown.suits(&setup) {
            return self.begin_game(setup, None);
        }
        let number = self.loads.get().wrapping_add(1);
        self.loads.set(number); // Any other load is out of date.
        let projection = settings::projection(&self.settings);
        let (list, year) = (setup.list, setup.year);
        let lod = self.map.camera_in(projection).lod();
        self.play.set_sensitive(false);
        self.result.root.set_sensitive(false);
        glib::spawn_future_local(glib::clone!(
            #[strong(rename_to = this)]
            self,
            async move {
                let world = gio::spawn_blocking(move || {
                    let atlas = store::load(projection, list, year)?;
                    let first = Level::build(&atlas.world, lod, map::now());
                    anyhow::Ok((Arc::new(atlas), Some((lod, first))))
                });
                let world = world.await;
                this.play.set_sensitive(true);
                this.result.root.set_sensitive(true);
                if !this.game_starts.is_wanted(start) {
                    return;
                }
                if this.loads.get() != number {
                    return this.start_game(setup); // Something else was loaded meanwhile.
                }
                match world {
                    Ok(Ok(world)) => return this.begin_game(setup, Some(world)),
                    Ok(Err(error)) => {
                        glib::g_critical!("ecumene", "cannot load the world: {error:#}");
                    }
                    Err(_) => glib::g_critical!("ecumene", "loading the world failed unexpectedly"),
                }
                this.toasts.add_toast(adw::Toast::new(&tr("The game could not be started")));
            }
        ));
    }

    /// `other` replaces the world that is shown.
    fn begin_game(self: &Rc<Self>, setup: Setup, other: Option<Shown>) {
        let Some(shown) = self.atlas.borrow().clone() else { return };
        let atlas = other.as_ref().map_or(&shown, |(atlas, _)| atlas).clone();
        let seed = glib::real_time() as u64;
        let Some(game) = Game::new(&atlas.world, &setup, seed) else { return };
        let earlier = self.round.take().map(|round| round.before);
        let before = earlier.unwrap_or_else(|| {
            let selected = self.map.selected().map(|hit| Known::new(hit, &shown.world));
            (self.map.camera(), selected)
        });
        if let Some((atlas, first)) = other {
            self.show(atlas, first);
        }
        let key = atlas.catalogs.of(setup.year).key(&setup);
        let best_before = settings::best(&self.settings, &key);
        let asked = setup.effective();
        let view = view_box(&atlas.world, &asked.continents);
        self.game_bar.begin(asked.topics.contains(&Topic::Flag));
        self.round.replace(Some(Round { game, setup, key, best_before, before }));
        self.close();
        self.card.reset();
        self.show_game(true);
        self.result.root.set_visible(false);
        self.refresh_game(None);
        self.map.fly_to(view);
        self.map.grab_focus();
    }

    /// Swaps what surrounds the map.
    fn show_game(&self, on: bool) {
        self.explore_bar.set_visible(!on);
        self.game_bar.root.set_visible(on);
        self.show_layers();
        // The pane stays closed, even when the window becomes wide or is swiped.
        self.split.set_pin_sidebar(on);
        self.split.set_enable_show_gesture(!on);
        // The rest of the menu is out of reach while its button is hidden.
        for name in ["search", "advanced", "check-updates"] {
            let action = self.window.lookup_action(name);
            if let Some(action) = action.and_downcast::<gio::SimpleAction>() {
                action.set_enabled(!on);
            }
        }
    }

    /// Shows the question and the state of every place. `right` was just clicked rightly and shines for a
    /// moment, unless it has turned gray, which says the same.
    fn refresh_game(self: &Rc<Self>, right: Option<Thing>) {
        let step = self.game_steps.get().wrapping_add(1);
        self.game_steps.set(step);
        let (round, atlas) = (self.round.borrow(), self.atlas.borrow());
        let (Some(Round { game, .. }), Some(atlas)) = (round.as_ref(), atlas.as_deref()) else {
            return;
        };
        match game.question() {
            Some(question) => {
                self.game_bar.ask(question, name(&atlas.world, question.thing));
            }
            None => self.game_bar.over(),
        }
        self.game_bar.count(game.found(), game.total());
        let world = &atlas.world;
        let mut marks: Vec<Mark> =
            world.places.iter().map(|p| game.mark(Thing::Place(p.id))).collect();
        let ids = (0..world.features.len()).map(|i| FeatureId(i as u16));
        let mut features: Vec<Mark> = ids.map(|id| game.mark(Thing::Feature(id))).collect();
        if let Some(right) = right.filter(|thing| game.mark(*thing) == Mark::Open) {
            match right {
                Thing::Place(id) => marks[id.index()] = Mark::Right,
                Thing::Feature(id) => features[id.index()] = Mark::Right,
            }
            glib::timeout_add_local_once(
                FLASH,
                glib::clone!(
                    #[weak(rename_to = this)]
                    self,
                    move || {
                        if this.game_steps.get() == step {
                            this.refresh_game(None);
                        }
                    }
                ),
            );
        }
        self.map.set_look(Some(Look {
            marks,
            features,
            group: game.group(),
            targets: game.targets(world),
            playing: game.question().is_some(),
        }));
    }

    pub(super) fn click_in_game(self: &Rc<Self>) {
        let click = self.map.clicked();
        let verdict = match self.round.borrow_mut().as_mut() {
            Some(round) => round.game.judge(&click),
            None => return,
        };
        if verdict == Verdict::Ignored {
            return;
        }
        self.refresh_game(match verdict {
            Verdict::Found(thing) => Some(thing),
            _ => None,
        });
        let (round, atlas) = (self.round.borrow(), self.atlas.borrow());
        let (Some(round), Some(atlas)) = (round.as_ref(), atlas.as_deref()) else { return };
        let score = Score { points: round.game.found() as u32, millis: None };
        settings::record(&self.settings, &round.key, score);
        let world = &atlas.world;
        let mistake = match verdict {
            Verdict::Ignored | Verdict::Found(_) | Verdict::Missed { .. } => return,
            Verdict::Won => None,
            Verdict::Lost { clicked, answer } => {
                let part = match answer {
                    Thing::Place(id) => world.places[id.index()].shape.main_part(),
                    Thing::Feature(id) => world.features[id.index()].bbox,
                };
                self.map.fly_to(with_surroundings(part));
                let clicked = clicked.map(|clicked| name(world, clicked).to_string());
                Some((clicked, name(world, answer).into()))
            }
        };
        let (total, best_before) = (round.game.total(), round.best_before);
        let reached_end = round.game.reached_end();
        self.result.show(&Ending { mistake, reached_end, score, total, best_before });
    }

    /// Returns to the map as it was before the game.
    fn leave_game(self: &Rc<Self>) {
        self.game_starts.cancel();
        let Some(round) = self.round.take() else { return };
        self.result.root.set_visible(false);
        self.show_game(false);
        self.map.set_look(None);
        let (camera, selected) = round.before;
        let shown = self.atlas.borrow().clone();
        let year = settings::year(&self.settings);
        let list = settings::list(&self.settings);
        // States of another year are others, even if some have the same names.
        let same = shown.as_ref().filter(|atlas| atlas.year() == year);
        let found = selected.as_ref().and_then(|known| known.find(&same?.world));
        if let Some(hit) = found {
            self.select(hit);
        }
        self.map.return_to(camera);
        self.map.grab_focus();
        // Games have a year and a list of their own.
        let fits = shown.is_some_and(|a| !needs_reload((a.year(), a.list), (year, list)));
        if self.reload_waits.replace(false) || !fits {
            glib::spawn_future_local(glib::clone!(
                #[strong(rename_to = this)]
                self,
                async move {
                    this.load().await;
                    // The map of the game may not have had it.
                    let missing = found.is_none() && this.map.selected().is_none();
                    if missing
                        && !this.is_playing()
                        && let Some(known) = selected
                        && let Some(atlas) = this.atlas.borrow().clone()
                        && let Some(hit) = known.find(&atlas.world)
                    {
                        this.select(hit);
                    }
                }
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_that_was_left_or_replaced_does_not_start() {
        let starts = Starts::default();
        let first = starts.begin();
        assert!(starts.is_wanted(first));
        let second = starts.begin();
        assert!(!starts.is_wanted(first), "another game was chosen while it loaded");
        assert!(starts.is_wanted(second));
        starts.cancel();
        assert!(!starts.is_wanted(second), "the player has quit while it loaded");
    }

    #[test]
    fn the_map_is_only_loaded_again_if_another_is_wanted() {
        let (iso, un) = (CountryList::Iso, CountryList::UnMembers);
        assert!(!needs_reload((None, iso), (None, iso)));
        assert!(needs_reload((None, iso), (None, un)), "a game with another list");
        assert!(needs_reload((None, iso), (Some(1914), iso)), "the old map comes back");
        assert!(needs_reload((Some(1914), iso), (None, iso)));
        assert!(needs_reload((Some(1914), iso), (Some(1815), iso)));
        assert!(!needs_reload((Some(1914), iso), (Some(1914), un)), "old maps have no list");
    }
}
