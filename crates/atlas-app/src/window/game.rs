//! Playing in the main window.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use atlas_core::continents::{Continent, view_box};
use atlas_core::game::{Game, Verdict};
use atlas_core::model::PlaceId;
use atlas_core::setup::Catalog;
use atlas_core::spatial::Hit;
use gtk::{gio, glib};

use super::Window;
use crate::game_ui::{self, Ending};
use crate::map::camera::Camera;
use crate::map::camera::with_surroundings;
use crate::map::gl::Level;
use crate::map::{self, Look};
use crate::settings;
use crate::store::{self, Atlas};

/// A game from its start until its result is closed.
pub(super) struct Round {
    game: Game,
    chosen: Vec<Continent>,
    key: String,
    best_before: u32,
    /// What was shown before, to return to.
    before: (Camera, Option<Hit>),
}

/// Today's world to play in, and its level of detail to draw at once.
type Today = (Arc<Atlas>, Option<(usize, Level)>);

impl Window {
    pub(super) fn connect_game(self: &Rc<Self>) {
        let on_click = |button: &gtk::Button, run: fn(&Rc<Self>)| {
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_| run(&this)
            ));
        };
        on_click(&self.play, Self::choose_continents);
        on_click(&self.game_bar.quit, |this| this.leave_game());
        on_click(&self.result.again, |this| {
            let chosen = this.round.borrow().as_ref().map(|r| r.chosen.clone());
            this.start_game(chosen.unwrap_or_default(), None);
        });
        on_click(&self.result.change, Self::choose_continents);
        on_click(&self.result.close, |this| this.leave_game());
    }

    /// Whether a game is on or its result is shown. The world must not change meanwhile, as places are
    /// known by their numbers.
    pub(super) fn is_playing(&self) -> bool {
        self.round.borrow().is_some()
    }

    fn choose_continents(self: &Rc<Self>) {
        let Some(atlas) = self.atlas.borrow().clone() else { return };
        if atlas.year().is_none() {
            self.choose_in(atlas, None);
            return;
        }
        // Games are about today's places. The old map stays until a game starts.
        let projection = settings::projection(&self.settings);
        let list = settings::list(&self.settings);
        let lod = self.map.camera_in(projection).lod();
        self.play.set_sensitive(false);
        glib::spawn_future_local(glib::clone!(
            #[strong(rename_to = this)]
            self,
            async move {
                let today = gio::spawn_blocking(move || {
                    let atlas = store::load(projection, list, None)?;
                    let first = Level::build(&atlas.world, lod, map::now());
                    anyhow::Ok((atlas, (lod, first)))
                });
                let today = today.await;
                this.play.set_sensitive(true);
                match today {
                    Ok(Ok((today, first))) => {
                        this.choose_in(Arc::new(today), Some(first));
                    }
                    Ok(Err(error)) => {
                        glib::g_critical!("ecumene", "cannot load the world: {error:#}");
                    }
                    Err(_) => glib::g_critical!("ecumene", "loading the world failed unexpectedly"),
                }
            }
        ));
    }

    /// Asks for the continents. `today` is shown once the game starts, if an old map is there by then,
    /// and `first` is its level of detail to draw at once.
    fn choose_in(self: &Rc<Self>, today: Arc<Atlas>, first: Option<(usize, Level)>) {
        let atlas = today.clone();
        let first = Cell::new(first);
        let start = glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |chosen| this.start_game(chosen, Some((today.clone(), first.take())))
        );
        game_ui::choose(&self.window, &atlas, &self.settings, start);
    }

    fn start_game(self: &Rc<Self>, chosen: Vec<Continent>, today: Option<Today>) {
        let shown = self.atlas.borrow().clone();
        let today = today.filter(|_| shown.as_ref().is_some_and(|a| a.year().is_some()));
        let Some(atlas) = today.as_ref().map(|(atlas, _)| atlas.clone()).or(shown) else { return };
        let setup = game_ui::find_places(atlas.list, &chosen);
        let seed = glib::real_time() as u64;
        let Some(game) = Game::new(&atlas.world, &setup, seed) else { return };
        let earlier = self.round.take().map(|round| round.before);
        // States are other places than those of today.
        let selected = self.map.selected().filter(|_| today.is_none());
        let before = earlier.unwrap_or_else(|| (self.map.camera(), selected));
        if let Some((today, first)) = today {
            self.loads.set(self.loads.get().wrapping_add(1)); // Any other load is out of date.
            self.show(today, first);
        }
        let key = Catalog::new(&atlas.world).key(&setup);
        let best_before = settings::best(&self.settings, &key);
        let view = view_box(&atlas.world, &chosen);
        self.round.replace(Some(Round { game, chosen, key, best_before, before }));
        self.close();
        self.card.reset();
        self.show_game(true);
        self.result.root.set_visible(false);
        self.refresh_game();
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

    /// Shows the question and the state of every place.
    fn refresh_game(&self) {
        let (round, atlas) = (self.round.borrow(), self.atlas.borrow());
        let (Some(Round { game, .. }), Some(atlas)) = (round.as_ref(), atlas.as_deref()) else {
            return;
        };
        match game.question() {
            Some(question) => self.game_bar.ask(&question.prompt),
            None => self.game_bar.over(),
        }
        self.game_bar.count(game.found(), game.total());
        let marks = atlas.world.places.iter().map(|p| game.mark(p.id)).collect();
        self.map.set_look(Some(Look { marks, playing: game.question().is_some() }));
    }

    pub(super) fn click_in_game(&self) {
        let click = self.map.clicked();
        let verdict = match self.round.borrow_mut().as_mut() {
            Some(round) => round.game.judge(&click),
            None => return,
        };
        if verdict == Verdict::Ignored {
            return;
        }
        self.refresh_game();
        let (round, atlas) = (self.round.borrow(), self.atlas.borrow());
        let (Some(round), Some(atlas)) = (round.as_ref(), atlas.as_deref()) else { return };
        let score = round.game.found();
        settings::record(&self.settings, &round.key, score as u32);
        let place = |id: PlaceId| &atlas.world.places[id.index()];
        let mistake = match verdict {
            Verdict::Ignored | Verdict::Found(_) => return,
            Verdict::Won => None,
            Verdict::Lost { clicked, answer } => {
                self.map.fly_to(with_surroundings(place(answer).shape.main_part()));
                Some((place(clicked).name.clone(), place(answer).name.clone()))
            }
        };
        let (total, best_before) = (round.game.total(), round.best_before);
        self.result.show(&Ending { mistake, score, total, best_before });
    }

    /// Returns to the map as it was before the game.
    fn leave_game(self: &Rc<Self>) {
        let Some(round) = self.round.take() else { return };
        self.result.root.set_visible(false);
        self.show_game(false);
        self.map.set_look(None);
        let (camera, selected) = round.before;
        if let Some(hit) = selected {
            self.select(hit);
        }
        self.map.return_to(camera);
        self.map.grab_focus();
        let shown = self.atlas.borrow().as_ref().and_then(|a| a.year());
        if self.reload_waits.replace(false) || shown != settings::year(&self.settings) {
            glib::spawn_future_local(glib::clone!(
                #[strong(rename_to = this)]
                self,
                async move { this.load().await }
            ));
        }
    }
}
