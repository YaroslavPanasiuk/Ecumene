//! Playing in the main window.

use std::rc::Rc;

use adw::prelude::*;
use atlas_core::continents::{Continent, places_in, view_box};
use atlas_core::game::{Game, Mode, Verdict, score_key};
use atlas_core::model::PlaceId;
use atlas_core::spatial::Hit;
use gtk::{gio, glib};

use super::Window;
use crate::game_ui::{self, Ending};
use crate::map::Look;
use crate::map::camera::Camera;
use crate::settings;

/// A game from its start until its result is closed.
pub(super) struct Round {
    game: Game,
    chosen: Vec<Continent>,
    key: String,
    best_before: u32,
    /// What was shown before, to return to.
    before: (Camera, Option<Hit>),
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
        on_click(&self.play, Self::choose_continents);
        on_click(&self.game_bar.quit, |this| this.leave_game());
        on_click(&self.result.again, |this| {
            let chosen = this.round.borrow().as_ref().map(|r| r.chosen.clone());
            this.start_game(chosen.unwrap_or_default());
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
        let start = glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |chosen| this.start_game(chosen)
        );
        game_ui::choose(&self.window, &atlas.world, &self.settings, start);
    }

    fn start_game(self: &Rc<Self>, chosen: Vec<Continent>) {
        let Some(atlas) = self.atlas.borrow().clone() else { return };
        let places = places_in(&atlas.world, &chosen);
        let seed = glib::real_time() as u64;
        let Some(game) = Game::new(&atlas.world, &places, seed) else { return };
        let earlier = self.round.take().map(|round| round.before);
        let before = earlier.unwrap_or_else(|| (self.map.camera(), self.map.selected()));
        let key = score_key(Mode::FindPlaces, &chosen);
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
        self.legend.root.set_visible(!on);
        // The pane stays closed, even when the window becomes wide or is swiped.
        self.split.set_pin_sidebar(on);
        self.split.set_enable_show_gesture(!on);
        // The rest of the menu is out of reach while its button is hidden.
        for name in ["search", "check-updates"] {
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
            Verdict::Ignored | Verdict::Found => return,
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
        if self.reload_waits.replace(false) {
            glib::spawn_future_local(glib::clone!(
                #[strong(rename_to = this)]
                self,
                async move { this.load().await }
            ));
        }
    }
}

/// Widens a box to about 1900 km, so that the player learns where in the world a tiny place is.
fn with_surroundings(bbox: [f32; 4]) -> [f32; 4] {
    const REGION: f32 = 0.3;
    let widen = |low: f32, high: f32| {
        let extra = (REGION - (high - low)).max(0.0) / 2.0;
        (low - extra, high + extra)
    };
    let ((left, right), (bottom, top)) = (widen(bbox[0], bbox[2]), widen(bbox[1], bbox[3]));
    [left, bottom, right, top]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tiny_place_is_shown_with_its_region() {
        let shown = with_surroundings([0.5, 0.2, 0.502, 0.201]);
        assert!(
            (shown[2] - shown[0] - 0.3).abs() < 1e-5 && (shown[3] - shown[1] - 0.3).abs() < 1e-5
        );
        assert!(((shown[0] + shown[2]) / 2.0 - 0.501).abs() < 1e-5, "in the middle");
        let large = [0.0, 0.0, 1.0, 0.5];
        assert_eq!(with_surroundings(large), large);
    }
}
