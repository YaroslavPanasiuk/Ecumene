//! Playing in the main window.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use atlas_core::continents::view_box;
use atlas_core::game::{Game, Mark, Question, Verdict};
use atlas_core::geography::FeatureId;
use atlas_core::lists::CountryList;
use atlas_core::model::{Place, World};
use atlas_core::ready::Ready;
use atlas_core::setup::{Pick, Setup, Topic};
use atlas_core::thing::Thing;
use atlas_core::timing::{Clock, Score};
use gtk::{gdk, gio, glib};

use super::Window;
use crate::game_menu;
use crate::game_ui::{Ending, Mistake, lesson_flag_size, millis_time};
use crate::i18n::{tr, trf};
use crate::learn_ui::Choice;
use crate::map::camera::{Camera, Covered, Screen, with_surroundings};
use crate::map::gl::Level;
use crate::map::{self, Look};
use crate::played;
use crate::reminder::{self, Profile};
use crate::settings;
use crate::side;
use crate::sound::Sound;
use crate::store::{self, Atlas, Catalogs, Known};

/// A game from its start until its result is closed.
pub(super) struct Round {
    game: Game,
    setup: Setup,
    /// Nothing if no best score can be kept.
    key: Option<String>,
    best_before: Score,
    clock: Clock,
    /// The time at the last right answer, in milliseconds.
    millis: u32,
    /// The time of the last mistake.
    missed_at: Duration,
    /// What was shown before, to return to.
    before: (Camera, Screen, Option<Known>),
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

    /// The number of the game that began last.
    fn latest(&self) -> u32 {
        self.0.get()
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

/// How long a natural place shines after a right answer if it does not turn gray.
const FLASH: Duration = Duration::from_millis(500);

/// How long the player is reminded of a country after a right answer, and how long it shines.
const REMINDER: Duration = Duration::from_secs(4);

/// How long a mistake is shown before the next question, unless the player goes on.
const LESSON: Duration = Duration::from_secs(5);

/// How long a mistake is shown at least. A click right after it was meant for the question.
const LESSON_MIN: Duration = Duration::from_millis(500);

fn can_skip(missed_at: Duration, now: Duration) -> bool {
    now.saturating_sub(missed_at) >= LESSON_MIN
}

/// Whether telling about something would answer a question, in which it fits as well.
fn gives_away(next: &Question, shown: Thing) -> bool {
    next.thing == shown || next.answers.contains(&shown)
}

/// What to play. A game whose end was reached is not lost, even by a mistake.
fn sound_of(verdict: Verdict, reached_end: bool, all_found: bool) -> Option<Sound> {
    match verdict {
        Verdict::Ignored => None,
        Verdict::Won if all_found => Some(Sound::Everything),
        Verdict::Found(_) | Verdict::Won => Some(Sound::Right),
        Verdict::Lost { .. } if !reached_end => Some(Sound::Lost),
        Verdict::Missed { .. } | Verdict::Lost { .. } => Some(Sound::Mistake),
    }
}

/// The time for a game's clock.
fn moment() -> Duration {
    Duration::from_micros(glib::monotonic_time().unsigned_abs())
}

fn name(world: &World, thing: Thing) -> &str {
    match thing {
        Thing::Place(id) => &world.places[id.index()].name,
        Thing::Feature(id) => &world.features[id.index()].name,
    }
}

/// The country of a unit. Nothing in games that are not about units.
fn home(world: &World, thing: Thing) -> Option<&Place> {
    let (Thing::Place(id), Some(parts)) = (thing, &world.parts) else { return None };
    Some(&parts.countries.places[parts.home[id.index()].index()])
}

/// Explains a mistake. Questions about nature are no occasion to tell about countries. Those of units are only named
/// if they differ, or if nothing was clicked.
fn mistake(world: &World, missed: &Question, clicked: Option<Thing>, is_large: bool) -> Mistake {
    let has_several = world.parts.as_ref().is_some_and(|parts| parts.countries.places.len() > 1);
    let country = |thing| home(world, thing).map(|country| country.id);
    let is_near = clicked.is_some_and(|clicked| country(clicked) == country(missed.thing));
    let profile = |thing: Thing| match thing {
        Thing::Place(id) if missed.topic.group().is_none() => {
            let mut profile = Profile::of(&world.places[id.index()], lesson_flag_size(is_large));
            if let Some(country) = home(world, thing).filter(|_| has_several && !is_near) {
                // Translators: a part of a country, such as a province, and then the country.
                profile.name = trf("{}, {}", &[&profile.name, &country.name]);
            }
            profile
        }
        _ => Profile::named(name(world, thing)),
    };
    Mistake::new(clicked.map(profile), profile(missed.thing), missed.topic)
}

/// What to show of something, in projected units.
fn main_box(world: &World, thing: Thing) -> [f32; 4] {
    match thing {
        Thing::Place(id) => world.places[id.index()].shape.main_part(),
        Thing::Feature(id) => world.features[id.index()].bbox,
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
        on_click(&self.game_bar.quit, |this| this.leave_game());
        on_click(&self.result.again, |this| {
            let setup = this.round.borrow().as_ref().map(|r| r.setup.clone());
            if let Some(setup) = setup {
                this.start_game(setup);
            }
        });
        on_click(&self.result.change, Self::choose_game);
        on_click(&self.result.close, |this| this.leave_game());
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                let is_space = matches!(key, gdk::Key::space | gdk::Key::KP_Space);
                if is_space && this.skip_lesson() {
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        self.map.add_controller(keys);
    }

    /// Whether a game is on or its result is shown. The world must not change meanwhile, as places are
    /// known by their numbers.
    pub(super) fn is_playing(&self) -> bool {
        self.round.borrow().is_some()
    }

    /// Starts what was chosen in Learn.
    pub(super) fn play(self: &Rc<Self>, choice: Choice) {
        match choice {
            Choice::Ready(ready) => self.play_setup(ready.setup(), ready != Ready::Mistakes),
            Choice::Again(setup) => self.play_setup(setup, true),
            Choice::Edit(setup) => self.choose_game_from(&setup),
            Choice::Remove(setup) => self.forget_game(&setup),
            Choice::Custom => self.choose_game(),
        }
    }

    /// No longer offers a game that was played. Its best score stays.
    fn forget_game(&self, setup: &Setup) {
        let Some(atlas) = self.atlas.borrow().clone() else { return };
        let at = self.games.position(setup);
        let played = settings::played(&self.learner().settings);
        let played = played::without(played, setup, &self.catalogs(&atlas));
        settings::set_played(&self.learner().settings, &played);
        self.arrange();
        self.games.focus_entry(at.unwrap_or(0));
    }

    /// Starts a game that needs no more choices, unless another one is loading. It may count as the last game.
    pub(super) fn play_setup(self: &Rc<Self>, setup: Setup, is_last: bool) {
        if !self.games.root.is_sensitive() {
            return;
        }
        if is_last {
            settings::set_game(&self.learner().settings, &setup);
        }
        self.start_game(setup);
    }

    /// Does not start a game that is still loading.
    pub(super) fn call_off_game(&self) {
        if !self.is_playing() {
            self.game_starts.cancel();
        }
    }

    /// Asks what to play, beginning with what is played now or was last.
    fn choose_game(self: &Rc<Self>) {
        let played = self.round.borrow().as_ref().map(|round| round.setup.clone());
        self.choose_game_from(&played.unwrap_or_else(|| settings::game(&self.learner().settings)));
    }

    /// The menu about subdivisions needs them to be counted, and appears once they are.
    fn choose_game_from(self: &Rc<Self>, first: &Setup) {
        if !first.has_units() || self.counted.get().is_some() {
            return self.show_menu(first);
        }
        let (counted, first, learner) = (self.counted_units(), first.clone(), self.learner());
        let latest = self.game_starts.latest();
        glib::spawn_future_local(async move {
            // Meanwhile another click may have opened it, the player began a game or left, or someone
            // else may be playing.
            let is_wanted = |this: &Rc<Self>| {
                this.game_starts.is_wanted(latest)
                    && this.window.visible_dialog().is_none()
                    && Rc::ptr_eq(&this.learner(), &learner)
            };
            if let Some(this) = counted.await.filter(is_wanted) {
                this.show_menu(&first);
            }
        });
    }

    fn show_menu(self: &Rc<Self>, first: &Setup) {
        let Some(atlas) = self.atlas.borrow().clone() else { return };
        let start = glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |setup| this.start_game(setup)
        );
        let progress = self.learner().notebook.progress().clone();
        let (catalogs, counted) = (self.catalogs(&atlas), self.counted_units());
        let uncounted = catalogs.clone();
        let counted = async move {
            let countries = counted.await?.counted.get();
            let with_units = |countries| Rc::new(Catalogs::clone(&uncounted).with_units(countries));
            Some(countries.map_or_else(|| uncounted.clone(), with_units))
        };
        game_menu::present(
            &self.window,
            first,
            catalogs,
            counted,
            &self.learner().settings,
            progress,
            start,
        );
    }

    /// Starts a game, first loading the world of its year, with its list of countries or of its units, unless that
    /// is shown already. The map stays as it is until then.
    fn start_game(self: &Rc<Self>, setup: Setup) {
        let Some(shown) = self.atlas.borrow().clone() else { return };
        let start = self.game_starts.begin();
        if shown.suits(&setup) {
            return self.begin_game(setup, None);
        }
        let number = self.loads.get().wrapping_add(1);
        self.loads.set(number); // Any other load is out of date.
        let projection = settings::projection(&self.settings);
        let wanted = setup.clone();
        let lod = self.map.camera_in(projection).lod();
        self.games.set_ready(false);
        self.result.root.set_sensitive(false);
        glib::spawn_future_local(glib::clone!(
            #[strong(rename_to = this)]
            self,
            async move {
                let world = gio::spawn_blocking(move || {
                    let atlas = store::load_game(projection, &wanted)?;
                    let first = Level::build(&atlas.world, lod, map::now());
                    anyhow::Ok((Arc::new(atlas), Some((lod, first))))
                });
                let world = world.await;
                this.games.set_ready(true);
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
        let game = Game::new(&atlas.world, &setup, &self.learner().notebook.progress(), seed);
        let Some(game) = game else {
            // "Play Again" after the last mistake was learnt.
            if setup.pick == Pick::Mistakes {
                self.toasts.add_toast(adw::Toast::new(&tr("No mistakes to practise here")));
            }
            return;
        };
        let catalogs = self.catalogs(&atlas);
        let played = played::add(settings::played(&self.learner().settings), &setup, &catalogs);
        settings::set_played(&self.learner().settings, &played);
        self.stop_reminding();
        let earlier = self.round.take().map(|round| round.before);
        let before = earlier.unwrap_or_else(|| {
            let selected = self.map.selected().map(|hit| Known::new(hit, &shown.world));
            (self.map.camera(), self.map.screen(), selected)
        });
        if let Some((atlas, first)) = other {
            self.show(atlas, first);
        }
        let catalog = catalogs.of(&setup);
        let key = catalogs.key_on(&atlas, &setup);
        let best = key.as_ref().map(|key| settings::best(&self.learner().settings, key));
        let best_before = best.unwrap_or_default();
        let asked = catalog.effective(&setup);
        let countries = atlas.world.parts.as_ref().map_or(&atlas.world, |parts| &parts.countries);
        let view = match atlas.countries.as_ref().map(|countries| &countries.frames[..]) {
            Some([only]) => *only,
            _ => view_box(countries, &asked.continents),
        };
        let has_flags = catalog.questions(&setup).iter().any(|(_, topic)| *topic == Topic::Flag);
        self.game_bar.begin(has_flags, setup.seconds.is_some(), setup.has_lives(), atlas.year());
        let limit = setup.seconds.map(|seconds| Duration::from_secs(seconds.into()));
        let clock = Clock::new(limit, moment());
        let missed_at = Duration::ZERO;
        let round = Round { game, setup, key, best_before, clock, millis: 0, missed_at, before };
        self.round.replace(Some(round));
        self.offer.root.popdown();
        self.close();
        self.card.reset();
        self.show_game(true);
        self.result.root.set_visible(false);
        self.fit_question();
        self.map.fly_to(view);
        self.map.grab_focus();
        self.keep_time();
    }

    /// Shows the time on every frame until the game is over or another one begins, and ends questions whose
    /// time is up.
    fn keep_time(self: &Rc<Self>) {
        let number = self.game_starts.latest();
        self.game_bar.card.add_tick_callback(glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[upgrade_or]
            glib::ControlFlow::Break,
            move |_, _| {
                if !this.game_starts.is_wanted(number) || !this.is_asking() {
                    return glib::ControlFlow::Break;
                }
                let verdict = match this.round.borrow_mut().as_mut() {
                    Some(round) => {
                        let now = moment();
                        this.game_bar.clock(round.clock.elapsed(now), round.clock.left(now));
                        if round.clock.is_up(now) { round.game.run_out() } else { Verdict::Ignored }
                    }
                    None => return glib::ControlFlow::Break,
                };
                this.follow(verdict);
                glib::ControlFlow::Continue
            }
        ));
    }

    /// Whether a game is on and not over, though it may be showing a mistake.
    fn is_asking(&self) -> bool {
        self.round.borrow().as_ref().is_some_and(|round| round.game.question().is_some())
    }

    /// Whether the result of a game is shown that ended with a mistake.
    pub(super) fn explains_loss(&self) -> bool {
        let round = self.round.borrow();
        let has_missed = round.as_ref().is_some_and(|round| round.game.missed().is_some());
        has_missed && self.result.root.is_visible()
    }

    /// Swaps what surrounds the map.
    fn show_game(&self, on: bool) {
        self.corners.iter().for_each(|corner| corner.set_visible(!on));
        self.handle.set_visible(!on);
        self.game_bar.set_visible(on);
        self.show_layers();
        // The rest of the menu is out of reach while its button is hidden.
        self.enable(
            &[
                "mode",
                "check-updates",
                "reset-practice",
                "profile",
                "add-profile",
                "manage-profiles",
            ],
            !on,
        );
        if !on {
            self.show_side();
        }
    }

    /// Shows the question in the size that suits the window, and tells the map how much of it that covers.
    /// While a mistake is explained, the next question will do that.
    pub(super) fn fit_question(self: &Rc<Self>) {
        let is_paused = |round: &Round| round.game.is_paused() || round.game.question().is_none();
        if self.round.borrow().as_ref().is_none_or(is_paused) {
            return;
        }
        self.refresh_game();
        self.game_top.set(self.game_bar.height(self.map.width()) + side::MARGIN);
        self.clear_map();
    }

    /// Whether the middle of a box can be seen, also beside a long explanation.
    fn is_in_sight(&self, part: [f32; 4]) -> bool {
        let middle = [(part[0] + part[2]) / 2.0, (part[1] + part[3]) / 2.0];
        let at = self.map.camera().to_screen(middle, self.map.size());
        self.map.is_in_view(part) && !self.is_under_question(at)
    }

    /// Whether the question or the explanation of a mistake covers a point of the map.
    fn is_under_question(&self, (x, y): (f32, f32)) -> bool {
        let card = self.game_bar.card.compute_bounds(&self.map);
        card.is_some_and(|card| card.contains_point(&gtk::graphene::Point::new(x, y)))
    }

    /// What the result leaves of the map. In low windows, it lies over some of that, too.
    pub(super) fn covered_by_result(&self) -> Covered {
        let bottom = (self.result_height() + side::MARGIN) as f32;
        Covered { bottom: bottom.min(self.map.height() as f32 / 2.0), ..Default::default() }
    }

    fn result_height(&self) -> i32 {
        self.result.root.measure(gtk::Orientation::Vertical, self.map.width()).1
    }

    /// What to bring into view after a mistake. `is_covered` tells of points of the screen.
    fn view_of(
        &self,
        atlas: &Atlas,
        answer: Thing,
        screen: Screen,
        is_covered: impl Fn((f32, f32)) -> bool,
    ) -> [f32; 4] {
        let part = main_box(&atlas.world, answer);
        match (&atlas.countries, home(&atlas.world, answer)) {
            (Some(countries), Some(home)) => {
                countries.view_of(home.id, part, atlas.projection, screen, is_covered)
            }
            _ => with_surroundings(part),
        }
    }

    /// Shows the question and the state of every place, and what shines after a right answer.
    fn refresh_game(self: &Rc<Self>) {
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
        self.game_bar.lives(game.lives());
        let world = &atlas.world;
        let mut marks: Vec<Mark> =
            world.places.iter().map(|p| game.mark(Thing::Place(p.id))).collect();
        let ids = (0..world.features.len()).map(|i| FeatureId(i as u16));
        let mut features: Vec<Mark> = ids.map(|id| game.mark(Thing::Feature(id))).collect();
        match self.shining.get() {
            // Also if it has turned gray, for as long as the card tells about it.
            Some(Thing::Place(id)) => marks[id.index()] = Mark::Right,
            Some(thing @ Thing::Feature(id)) if game.mark(thing) == Mark::Open => {
                features[id.index()] = Mark::Right;
            }
            _ => {}
        }
        self.map.set_look(Some(Look {
            marks,
            features,
            group: game.group(),
            targets: game.targets(world),
            finished: self.shining.get().filter(|thing| game.mark(*thing) == Mark::Found),
            playing: game.question().is_some() && !game.is_paused(),
        }));
    }

    /// Lets what was just found shine for a while, and tells about it if it is a country or a unit. `refresh_game`
    /// has to follow.
    fn remind(self: &Rc<Self>, right: Thing) {
        self.stop_reminding();
        let (round, atlas) = (self.round.borrow(), self.atlas.borrow());
        let (Some(round), Some(atlas)) = (round.as_ref(), atlas.as_deref()) else { return };
        let next = round.game.question();
        let time = match right {
            Thing::Place(_) if next.is_some_and(|next| gives_away(next, right)) => return,
            Thing::Place(id) => {
                let place = &atlas.world.places[id.index()];
                let country = home(&atlas.world, right).map(|country| country.name.clone());
                let profile = Profile { country, ..Profile::of(place, reminder::FLAG) };
                self.reminder.show(&profile);
                REMINDER
            }
            Thing::Feature(_) => FLASH,
        };
        self.shining.set(Some(right));
        let number = self.shines.get();
        glib::timeout_add_local_once(
            time,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                move || {
                    // Another guess has ended this already, and may have begun the next.
                    if this.shines.get() == number {
                        this.stop_reminding();
                        this.refresh_game();
                    }
                }
            ),
        );
    }

    fn stop_reminding(&self) {
        self.shines.set(self.shines.get().wrapping_add(1));
        self.shining.set(None);
        self.reminder.hide();
    }

    pub(super) fn click_in_game(self: &Rc<Self>) {
        if self.skip_lesson() {
            return;
        }
        if self.is_asking()
            && let Some((country, at)) = self.map.clicked_closed()
        {
            return self.map.fly_to_closed(country, at); // It is no guess.
        }
        let click = self.map.clicked();
        let verdict = match self.round.borrow_mut().as_mut() {
            Some(round) => round.game.judge(&click),
            None => return,
        };
        self.follow(verdict);
    }

    /// Does what the rules said about a click or about time that is up.
    fn follow(self: &Rc<Self>, verdict: Verdict) {
        let now = moment();
        match (verdict, self.round.borrow_mut().as_mut()) {
            (Verdict::Ignored, _) | (_, None) => return,
            (Verdict::Found(_) | Verdict::Won, Some(round)) => {
                round.millis = round.clock.elapsed(now).as_millis() as u32;
                let points = round.game.found() as u32;
                let score = Score { points, millis: Some(round.millis) };
                if let Some(key) = round.key.as_deref().filter(|_| round.setup.has_score()) {
                    settings::record(&self.learner().settings, key, score);
                }
                if verdict == Verdict::Won {
                    round.clock.pause(now);
                } else {
                    round.clock.ask(now);
                }
            }
            (Verdict::Missed { .. } | Verdict::Lost { .. }, Some(round)) => {
                round.clock.pause(now);
                round.missed_at = now;
            }
        }
        if let Some(round) = self.round.borrow().as_ref()
            && let Some((id, is_right)) = round.game.answered()
        {
            self.learner().notebook.note(id, is_right);
        }
        match verdict {
            Verdict::Found(thing) => self.remind(thing),
            _ => self.stop_reminding(),
        }
        self.refresh_game();
        let (round, atlas) = (self.round.borrow(), self.atlas.borrow());
        let (Some(round), Some(atlas)) = (round.as_ref(), atlas.as_deref()) else { return };
        let (world, game) = (&atlas.world, &round.game);
        let sound = sound_of(verdict, game.reached_end(), game.found() == game.total());
        if let Some(sound) = sound.filter(|_| self.settings.boolean(settings::SOUNDS)) {
            self.sounds.play(sound);
        }
        let mistake = match verdict {
            Verdict::Ignored | Verdict::Found(_) => return,
            Verdict::Won => None,
            Verdict::Missed { clicked, answer } => {
                if let Some(missed) = game.missed() {
                    let is_large = !self.game_bar.is_narrow();
                    self.game_bar.teach(&mistake(world, missed, clicked, is_large));
                }
                self.bring_into_view(answer);
                return self.go_on_later();
            }
            Verdict::Lost { clicked, .. } => {
                game.missed().map(|missed| mistake(world, missed, clicked, false))
            }
        };
        // What counts, without the time since the last right answer.
        self.game_bar.clock(millis_time(round.millis), round.clock.left(now));
        self.result.show(&Ending {
            mistake,
            reached_end: round.game.reached_end(),
            score: Score { points: round.game.found() as u32, millis: Some(round.millis) },
            total: round.game.total(),
            best_before: round.setup.has_score().then_some(round.best_before),
            first_time: round.setup.repeats().then(|| round.game.right_first_time()),
        });
        if let Verdict::Lost { answer, .. } = verdict {
            let screen = Screen { covered: self.covered_by_result(), ..self.map.screen() };
            let top = screen.size.1 - self.result_height() as f32;
            self.map.fly_to(self.view_of(atlas, answer, screen, |(_, y)| y > top));
        }
        // The flight that has just begun goes to what is free.
        self.clear_map();
    }

    /// Moves the map if it does not show the middle of an answer, or if the country of a unit would close with the
    /// next question. Does nothing if the game goes on before that is known.
    fn bring_into_view(self: &Rc<Self>, answer: Thing) {
        let step = self.game_steps.get();
        // The explanation may take room from the map, which has its new size only after the next frame.
        let is_laid_out = Cell::new(false);
        self.map.add_tick_callback(glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[upgrade_or]
            glib::ControlFlow::Break,
            move |map, _| {
                if this.game_steps.get() != step {
                    return glib::ControlFlow::Break;
                }
                if !is_laid_out.replace(true) {
                    return glib::ControlFlow::Continue;
                }
                let atlas = this.atlas.borrow();
                let Some(atlas) = atlas.as_deref() else { return glib::ControlFlow::Break };
                let country = home(&atlas.world, answer);
                // What is in sight on the way to a closed country may not be there at the end.
                let stays = country
                    .is_none_or(|country| map.is_country_large(country.id) && !map.is_flying());
                if !stays || !this.is_in_sight(main_box(&atlas.world, answer)) {
                    let is_covered = |at| this.is_under_question(at);
                    map.fly_to(this.view_of(atlas, answer, map.screen(), is_covered));
                }
                glib::ControlFlow::Break
            }
        ));
    }

    /// Asks the next question once the player has had time to understand the mistake, unless they went on
    /// already, or the game was left or replaced.
    fn go_on_later(self: &Rc<Self>) {
        let number = self.game_starts.latest();
        let step = self.game_steps.get();
        glib::timeout_add_local_once(
            LESSON,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                move || {
                    // Another step is another question, or even its mistake.
                    if this.game_starts.is_wanted(number) && this.game_steps.get() == step {
                        this.go_on();
                    }
                }
            ),
        );
    }

    /// Asks the next question after a mistake.
    fn go_on(self: &Rc<Self>) {
        if let Some(round) = self.round.borrow_mut().as_mut() {
            round.game.go_on();
            round.clock.ask(moment());
        }
        self.refresh_game();
    }

    /// Goes on if a mistake has been shown for a moment. Returns whether one is being shown, as a click or
    /// key then means nothing else.
    fn skip_lesson(self: &Rc<Self>) -> bool {
        let missed_at = match self.round.borrow().as_ref() {
            Some(round) if round.game.is_paused() => round.missed_at,
            _ => return false,
        };
        if can_skip(missed_at, moment()) {
            self.go_on();
        }
        true
    }

    /// Returns to the map as it was before the game.
    fn leave_game(self: &Rc<Self>) {
        self.game_starts.cancel();
        let Some(round) = self.round.take() else { return };
        self.stop_reminding();
        self.result.root.set_visible(false);
        self.show_game(false);
        self.map.set_look(None);
        let (camera, screen, selected) = round.before;
        let shown = self.atlas.borrow().clone();
        let year = settings::year(&self.settings);
        let list = settings::list(&self.settings);
        // States of another year are others, even if some have the same names. Units are no countries.
        let is_same = |atlas: &&Arc<Atlas>| atlas.year() == year && atlas.countries.is_none();
        let same = shown.as_ref().filter(is_same);
        let found = selected.as_ref().and_then(|known| known.find(&same?.world));
        if let Some(hit) = found {
            self.select(hit);
        }
        self.map.return_to(camera, screen);
        if self.is_learning() {
            self.games.focus();
        } else {
            self.map.grab_focus();
        }
        // Games have a year and a list of their own, or a map of units.
        let fits = same.is_some_and(|a| !needs_reload((a.year(), a.list), (year, list)));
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
    use std::time::Instant;

    use gtk::glib::translate::IntoGlib;

    use crate::layers::Layers;
    use crate::settings::Mode;
    use atlas_core::progress::Level;
    use atlas_core::spatial::Hit;

    use super::*;

    mod menu;
    mod profiles;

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
    fn a_lesson_cannot_be_skipped_by_a_late_click() {
        let at = Duration::from_millis;
        assert!(!can_skip(at(7000), at(7000)));
        assert!(!can_skip(at(7000), at(7499)));
        assert!(can_skip(at(7000), at(7500)));
    }

    #[test]
    fn every_verdict_has_its_sound() {
        let (clicked, answer) = (None, Thing::Feature(FeatureId(0)));
        let (missed, lost) =
            (Verdict::Missed { clicked, answer }, Verdict::Lost { clicked, answer });
        assert_eq!(sound_of(Verdict::Ignored, false, false), None);
        assert_eq!(sound_of(Verdict::Found(answer), false, false), Some(Sound::Right));
        assert_eq!(sound_of(missed, false, false), Some(Sound::Mistake));
        assert_eq!(sound_of(lost, false, false), Some(Sound::Lost));
        assert_eq!(sound_of(lost, true, false), Some(Sound::Mistake), "lives were left");
        assert_eq!(sound_of(Verdict::Won, true, true), Some(Sound::Everything));
        assert_eq!(sound_of(Verdict::Won, true, false), Some(Sound::Right), "some were missed");
    }

    fn wait(until: impl Fn() -> bool, at_most: Duration) -> bool {
        let (context, start) = (glib::MainContext::default(), Instant::now());
        while !until() && start.elapsed() < at_most {
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(2));
        }
        until()
    }

    /// Each test needs a name of its own, as they share a process.
    fn open(test: &str) -> Rc<Window> {
        adw::init().unwrap();
        crate::load_style(); // What is measured depends on it.
        let id = format!("{}.{test}", crate::APP_ID);
        let flags = gio::ApplicationFlags::NON_UNIQUE;
        let app = adw::Application::builder().application_id(id).flags(flags).build();
        app.register(gio::Cancellable::NONE).unwrap();
        Window::new(&app, true)
    }

    /// Run with `GSETTINGS_BACKEND=memory`, or it changes the user's best scores.
    #[gtk::test]
    #[ignore = "needs a display and takes ten seconds"]
    fn lessons_wait_or_are_skipped() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        let w = open("Lessons");
        w.window.present();
        let s = Duration::from_secs;
        assert!(wait(|| w.atlas.borrow().is_some(), s(20)), "the world loads");
        w.start_game(Setup { lives: Some(9), ..settings::game(&w.learner().settings) });
        assert!(wait(|| w.is_asking(), s(20)), "the game starts");
        let is_paused = || w.round.borrow().as_ref().unwrap().game.is_paused();
        let miss = || {
            let verdict = w.round.borrow_mut().as_mut().unwrap().game.run_out();
            w.follow(verdict);
            assert!(is_paused());
        };
        let press_space = || {
            let keys = w.map.observe_controllers();
            let keys = (0..keys.n_items()).filter_map(|i| keys.item(i)?.downcast().ok());
            let args = (gdk::Key::space.into_glib(), 0_u32, gdk::ModifierType::empty());
            keys.filter(|keys: &gtk::EventControllerKey| {
                keys.emit_by_name::<bool>("key-pressed", &[&args.0, &args.1, &args.2])
            })
            .count()
        };

        let first = Instant::now();
        miss();
        w.click_in_game();
        assert!(is_paused(), "too early to skip");
        wait(|| false, Duration::from_millis(600));
        w.click_in_game();
        assert!(!is_paused(), "a click goes on");
        assert_eq!(w.round.borrow().as_ref().unwrap().game.lives(), Some(8), "it is no answer");
        assert_eq!(press_space(), 0, "Space means nothing during a question");

        wait(|| false, s(1));
        let second = Instant::now();
        miss();
        wait(|| first.elapsed() > LESSON + Duration::from_millis(300), s(6));
        assert!(is_paused(), "the timer of the skipped lesson does not end this one");
        assert!(wait(|| !is_paused(), s(6)), "it ends by itself");
        assert!(second.elapsed() >= LESSON, "after {:?}", second.elapsed());

        miss();
        wait(|| false, Duration::from_millis(600));
        assert_eq!(press_space(), 1);
        assert!(!is_paused(), "Space goes on");
        w.leave_game();
        w.window.destroy();
    }

    /// Pictures and labels that are not hidden, by their number and text.
    fn shown_in(of: &gtk::Widget) -> (usize, Vec<String>) {
        let mut found = (0, vec![]);
        let children = std::iter::successors(of.first_child(), |child| child.next_sibling());
        for child in children.filter(|child| child.is_visible()) {
            if let Some(label) = child.downcast_ref::<gtk::Label>() {
                found.1.push(label.label().into());
            }
            found.0 += usize::from(child.is::<gtk::Picture>());
            let (pictures, texts) = shown_in(&child);
            found.0 += pictures;
            found.1.extend(texts);
        }
        found
    }

    /// Run with `GSETTINGS_BACKEND=memory`, or it changes the user's best scores.
    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_wrong_flag_is_shown() {
        let w = open("Flags");
        w.window.present();
        let s = Duration::from_secs;
        assert!(wait(|| w.atlas.borrow().is_some(), s(20)), "the world loads");
        // Returns the texts that name the clicked and the right place.
        let miss = || {
            let world = w.atlas.borrow().as_ref().unwrap().world.clone();
            let (verdict, texts) = {
                let mut round = w.round.borrow_mut();
                let game = &mut round.as_mut().unwrap().game;
                let asked = game.question().unwrap().clone();
                let is_wrong = |thing: &Thing| {
                    game.mark(*thing) == Mark::Open && !asked.answers.contains(thing)
                };
                let with_flags = world.places.iter().filter(|p| p.flag().is_some());
                let clicked = with_flags.map(|p| Thing::Place(p.id)).find(is_wrong).unwrap();
                let click = atlas_core::spatial::Click { on: Some(clicked), reach: vec![clicked] };
                let says = if asked.topic == Topic::Flag {
                    "has this flag"
                } else {
                    "is marked on the map"
                };
                let right = format!("{} {says}", name(&world, asked.thing));
                let mut texts = vec![format!("That was {}", name(&world, clicked)), right];
                for thing in [clicked, asked.thing] {
                    let Thing::Place(id) = thing else { panic!("only countries are asked") };
                    let capital = world.places[id.index()].capital();
                    texts.extend(capital.map(|city| format!("Capital: {city}")));
                }
                (game.judge(&click), texts)
            };
            w.follow(verdict);
            (verdict, texts)
        };
        let bar = || {
            let (pictures, mut texts) = shown_in(w.game_bar.card.upcast_ref());
            texts.extend(shown_in(w.game_bar.status.upcast_ref()).1);
            (pictures, texts)
        };
        let about = |topic| Setup { topics: vec![topic], ..settings::game(&w.learner().settings) };
        for topic in Topic::COUNTRIES {
            w.start_game(Setup { lives: None, ..about(topic) });
            assert!(wait(|| w.is_asking(), s(20)), "the game starts");
            let asked = usize::from(topic == Topic::Flag);
            assert_eq!(bar().0, asked, "that of the question");
            assert!(bar().1.contains(&"♥ ∞".to_string()));

            let (verdict, texts) = miss();
            let (pictures, shown) = bar();
            let missed = w.round.borrow().as_ref().unwrap().game.missed().unwrap().clone();
            let Thing::Place(answer) = missed.thing else { panic!("a place was asked") };
            // Some have none, which only questions about flags leave out.
            let has_flag = |id: atlas_core::model::PlaceId| {
                w.atlas.borrow().as_ref().unwrap().world.places[id.index()].flag().is_some()
            };
            let right = usize::from(has_flag(answer));
            assert_eq!(pictures, 1 + right, "{topic:?}");
            assert!(texts.iter().all(|text| shown.contains(text)), "{texts:?} in {shown:?}");
            // The same with a place that has no flag.
            let Verdict::Missed { clicked, .. } = verdict else { panic!("lives are left") };
            let mut world = w.atlas.borrow().as_ref().unwrap().world.clone();
            let Some(Thing::Place(id)) = clicked else { panic!("a place was clicked") };
            world.places[id.index()].flag_png = None;
            w.game_bar.teach(&mistake(&world, &missed, clicked, true));
            let (pictures, shown) = bar();
            assert_eq!(pictures, right);
            assert!(texts.iter().all(|text| shown.contains(text)), "{texts:?} in {shown:?}");
            w.go_on();
            let (pictures, shown) = bar();
            assert_eq!(pictures, asked);
            let is_told = |text: &String| text.starts_with("Capital: ");
            assert_eq!(shown.iter().any(is_told), topic == Topic::Capital, "only if it is asked");
        }

        w.start_game(Setup { lives: Some(1), ..about(Topic::Flag) });
        let (_, texts) = miss();
        let (pictures, shown) = shown_in(w.result.root.upcast_ref());
        assert_eq!(pictures, 2);
        assert!(texts.iter().all(|text| shown.contains(text)), "{texts:?} in {shown:?}");
        assert_eq!(bar().0, 0);
        w.leave_game();
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_mistake_about_nature_only_names() {
        let w = open_learn("NatureLesson");
        let topics = vec![Topic::Nature(atlas_core::geography::Group::Seas)];
        w.start_game(Setup { topics, lives: None, ..Ready::World.setup() });
        assert!(wait(|| w.is_asking(), Duration::from_secs(20)), "the game starts");
        let verdict = w.round.borrow_mut().as_mut().unwrap().game.run_out();
        w.follow(verdict);
        let (pictures, texts) = shown_in(w.game_bar.card.upcast_ref());
        assert_eq!(pictures, 0);
        assert!(!texts.iter().any(|text| text.starts_with("Capital:")), "{texts:?}");
        w.leave_game();
        w.window.destroy();
    }

    #[test]
    fn a_reminder_never_answers_the_next_question() {
        let place = |id| Thing::Place(atlas_core::model::PlaceId(id));
        let next = Question {
            id: "x".into(),
            prompt: atlas_core::game::Prompt::Name("x".into()),
            thing: place(1),
            answers: vec![place(1), place(2)],
            topic: Topic::Flag,
        };
        assert!(gives_away(&next, place(1)) && gives_away(&next, place(2)));
        assert!(!gives_away(&next, place(3)));
    }

    /// Clicks what is asked for, and returns it.
    fn answer(w: &Rc<Window>) -> Thing {
        let (verdict, asked) = {
            let mut round = w.round.borrow_mut();
            let game = &mut round.as_mut().unwrap().game;
            let asked = game.question().unwrap().thing;
            let click = atlas_core::spatial::Click { on: Some(asked), reach: vec![asked] };
            (game.judge(&click), asked)
        };
        w.follow(verdict);
        asked
    }

    /// Whether the card tells about a place, and only that one shines.
    fn reminds_of(w: &Window, thing: Thing) -> bool {
        let Thing::Place(id) = thing else { panic!("only countries have a card") };
        let atlas = w.atlas.borrow().clone().unwrap();
        let place = &atlas.world.places[id.index()];
        let (pictures, texts) = shown_in(w.reminder.root.upcast_ref());
        let mut expected = vec![place.name.clone()];
        expected.extend(place.capital().map(|city| format!("Capital: {city}")));
        let is_right =
            |p: &&atlas_core::model::Place| w.map.mark(Thing::Place(p.id)) == Mark::Right;
        let shining: Vec<_> = atlas.world.places.iter().filter(is_right).map(|p| p.id).collect();
        let has_flag = pictures == usize::from(place.flag().is_some());
        w.reminder.root.is_visible() && texts == expected && has_flag && shining == [id]
    }

    fn reminds_of_nothing(w: &Window) -> bool {
        let atlas = w.atlas.borrow().clone().unwrap();
        let is_right = |p: &atlas_core::model::Place| w.map.mark(Thing::Place(p.id)) == Mark::Right;
        !w.reminder.root.is_visible() && !atlas.world.places.iter().any(is_right)
    }

    fn start(w: &Rc<Window>, setup: Setup) {
        w.start_game(setup);
        assert!(wait(|| w.is_asking(), Duration::from_secs(20)), "the game starts");
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_result_begins_at_its_top() {
        let w = open_learn("ResultTop");
        resize(&w, 360, 300);
        let lose = || {
            start(&w, Setup { lives: Some(1), ..Ready::World.setup() });
            let atlas = w.atlas.borrow().clone().unwrap();
            let verdict = {
                let mut round = w.round.borrow_mut();
                let game = &mut round.as_mut().unwrap().game;
                let asked = game.question().unwrap().thing;
                let is_wrong = |p: &&atlas_core::model::Place| {
                    let thing = Thing::Place(p.id);
                    p.flag().is_some() && thing != asked && game.mark(thing) == Mark::Open
                };
                let wrong = Thing::Place(atlas.world.places.iter().find(is_wrong).unwrap().id);
                game.judge(&atlas_core::spatial::Click { on: Some(wrong), reach: vec![wrong] })
            };
            w.follow(verdict);
            wait(|| false, Duration::from_millis(600));
        };
        let at = w.result.scroller.vadjustment();
        lose();
        at.set_value(at.upper());
        assert!(at.value() > 20.0, "there is more than fits");
        lose();
        assert_eq!(at.value(), 0.0);
        w.leave_game();
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn old_maps_remind_of_the_capital_of_their_time() {
        let w = open_learn("OldReminder");
        start(&w, Setup { topics: vec![Topic::Capital], year: Some(1914), ..Ready::World.setup() });
        assert!(is_shown(&w, 1914));
        let found = answer(&w);
        assert!(reminds_of(&w, found));
        let (_, texts) = shown_in(w.reminder.root.upcast_ref());
        assert!(texts.iter().any(|text| text.starts_with("Capital: ")), "{texts:?}");
        w.leave_game();
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_result_does_not_cover_the_answer() {
        let w = open_learn("ResultRoom");
        for (width, height) in [(1100, 700), (360, 640)] {
            resize(&w, width, height);
            let continents = vec![atlas_core::continents::Continent::Africa];
            start(&w, Setup { continents, lives: Some(1), ..Ready::World.setup() });
            let atlas = w.atlas.borrow().clone().unwrap();
            let (verdict, asked) = {
                let mut round = w.round.borrow_mut();
                let game = &mut round.as_mut().unwrap().game;
                let asked = game.question().unwrap().thing;
                let is_wrong = |thing: &Thing| *thing != asked && game.mark(*thing) == Mark::Open;
                let all = atlas.world.places.iter().map(|p| Thing::Place(p.id));
                let wrong = all.into_iter().find(is_wrong).unwrap();
                let click = atlas_core::spatial::Click { on: Some(wrong), reach: vec![wrong] };
                (game.judge(&click), asked)
            };
            w.follow(verdict);
            wait(|| false, Duration::from_millis(1500));
            let part = main_box(&atlas.world, asked);
            let middle = [(part[0] + part[2]) / 2.0, (part[1] + part[3]) / 2.0];
            let (_, y) = w.map.camera().to_screen(middle, w.map.size());
            let result = bounds(&w, &w.result.root);
            assert!(y > 0.0 && y < result.y(), "{width}: {y} under {result:?}");
            w.leave_game();
        }
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_right_guess_is_followed_by_a_reminder() {
        let w = open_learn("Reminder");
        for (topic, gray_out) in
            [(Topic::Location, true), (Topic::Flag, false), (Topic::Capital, true)]
        {
            start(&w, Setup { topics: vec![topic], gray_out, ..Ready::World.setup() });
            assert!(reminds_of_nothing(&w));
            let found = answer(&w);
            assert!(reminds_of(&w, found), "{topic:?}");
            let asks = w.round.borrow().as_ref().unwrap().game.question().unwrap().thing;
            assert_ne!(asks, found, "the next question is there");
            resize(&w, 700, 600);
            assert!(reminds_of(&w, found), "{topic:?} in another size");
            resize(&w, 1280, 720);
            assert!(wait(|| reminds_of_nothing(&w), Duration::from_secs(5)), "{topic:?}");
        }
        w.leave_game();
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_reminder_ends_with_the_next_guess() {
        let w = open_learn("NextReminder");
        start(&w, Setup { lives: None, ..Ready::World.setup() });
        answer(&w);
        wait(|| false, Duration::from_secs(2));
        let second = answer(&w);
        assert!(reminds_of(&w, second));
        wait(|| false, Duration::from_millis(2500));
        assert!(reminds_of(&w, second), "the first one's time does not end it");
        let verdict = w.round.borrow_mut().as_mut().unwrap().game.run_out();
        w.follow(verdict);
        assert!(reminds_of_nothing(&w), "after a mistake");
        w.go_on();
        answer(&w);
        w.leave_game();
        assert!(!w.reminder.root.is_visible(), "after the game");
        start(&w, Ready::World.setup());
        answer(&w);
        start(&w, Ready::Flags.setup());
        assert!(wait(|| reminds_of_nothing(&w), Duration::from_secs(1)), "in another game");
        w.leave_game();
        w.window.destroy();
    }

    /// Whatever shone before the last answer must not stay either.
    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_reminder_does_not_outlast_the_game() {
        let w = open_learn("LastReminder");
        start(&w, Setup { limit: Some(2), ..Ready::World.setup() });
        answer(&w);
        assert!(w.reminder.root.is_visible());
        answer(&w);
        assert!(w.result.root.is_visible() && reminds_of_nothing(&w));
        w.leave_game();
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_reminder_hides_if_the_same_country_is_asked_next() {
        let w = open_learn("SameCountry");
        start(&w, Setup { topics: Topic::COUNTRIES.to_vec(), ..Ready::World.setup() });
        let found = answer(&w);
        assert!(reminds_of(&w, found));
        // Games avoid this, but cannot always.
        let asked = w.round.borrow().as_ref().unwrap().game.question().unwrap().thing;
        w.remind(asked);
        w.refresh_game();
        assert!(reminds_of_nothing(&w));
        w.leave_game();
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_reminder_is_out_of_the_way() {
        let w = open_learn("ReminderRoom");
        for (width, height) in [(1280, 720), (360, 300)] {
            resize(&w, width, height);
            play_flags(&w);
            answer(&w);
            let long = "Saint Helena, Ascension and Tristan da Cunha";
            let atlas = w.atlas.borrow().clone().unwrap();
            let place = atlas.world.places.iter().find(|place| place.flag().is_some()).unwrap();
            w.reminder.show(&Profile {
                name: long.into(),
                capital: Some("Edinburgh of the Seven Seas".into()),
                ..Profile::of(place, reminder::FLAG)
            });
            wait(|| false, Duration::from_millis(500));
            let card = bounds(&w, &w.reminder.root);
            let window = gtk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
            assert!(window.contains_rect(&card) && card.height() > 20.0, "{card:?}");
            let bar = &w.game_bar;
            let parts: [&gtk::Widget; 3] =
                [bar.card.upcast_ref(), bar.quit.upcast_ref(), bar.status.upcast_ref()];
            for part in parts {
                let part = bounds(&w, part);
                assert!(card.intersection(&part).is_none(), "{width}: {card:?} meets {part:?}");
            }
            assert!(!w.reminder.root.can_target(), "clicks are for the map");
            w.leave_game();
        }
        w.window.destroy();
    }

    /// Run with `GSETTINGS_BACKEND=memory`, or it changes the user's best scores.
    #[gtk::test]
    #[ignore = "needs a display"]
    fn both_flags_fit_a_narrow_window() {
        let w = open("NarrowFlags");
        w.window.set_default_size(360, 640);
        w.window.present();
        let s = Duration::from_secs;
        assert!(wait(|| w.atlas.borrow().is_some(), s(20)), "the world loads");
        let flags = Setup { topics: vec![Topic::Flag], ..settings::game(&w.learner().settings) };
        let miss = || {
            let verdict = {
                let atlas = w.atlas.borrow();
                let world = &atlas.as_ref().unwrap().world;
                let mut round = w.round.borrow_mut();
                let game = &mut round.as_mut().unwrap().game;
                let asked = game.question().unwrap().clone();
                let is_wrong = |thing: &Thing| {
                    game.mark(*thing) == Mark::Open && !asked.answers.contains(thing)
                };
                let with_flags =
                    world.places.iter().filter(|p| p.flag().is_some() && p.capital().is_some());
                let clicked = with_flags.map(|p| Thing::Place(p.id)).find(is_wrong).unwrap();
                game.judge(&atlas_core::spatial::Click { on: Some(clicked), reach: vec![clicked] })
            };
            w.follow(verdict);
        };
        // A flag is clearly closer to its own text above it than to the next one.
        let is_grouped = |text: &gtk::Widget, flag: &gtk::Widget, next: &gtk::Widget| {
            let (text, flag, next) = (bounds(&w, text), bounds(&w, flag), bounds(&w, next));
            let own = flag.y() - text.y() - text.height();
            let other = next.y() - flag.y() - flag.height();
            assert!(own >= 0.0 && other > 2.0 * own, "{own} above and {other} below");
        };
        // The middle of the map, where nothing stops it from moving.
        let part = loop {
            w.start_game(Setup { lives: None, ..flags.clone() });
            assert!(wait(|| w.is_asking(), s(20)), "the game starts");
            let asked = w.round.borrow().as_ref().unwrap().game.question().unwrap().thing;
            let part = main_box(&w.atlas.borrow().as_ref().unwrap().world, asked);
            if (part[1] + part[3]).abs() < 0.5 && (part[0] + part[2]).abs() < 3.0 {
                break part;
            }
        };
        wait(|| false, s(1));
        // Just below the question, which is about to grow.
        let (mut camera, size) = (w.map.camera(), w.map.size());
        camera.frame(with_surroundings(part), size);
        let middle = [(part[0] + part[2]) / 2.0, (part[1] + part[3]) / 2.0];
        let below = |card: gtk::graphene::Rect| card.y() + card.height();
        let end = below(bounds(&w, &w.game_bar.card));
        camera.center[1] = middle[1] - (size.1 / 2.0 - end - 14.0) / camera.scale;
        w.map.set_camera(camera);
        assert!(w.map.is_in_view(part));
        miss();
        wait(|| false, Duration::from_millis(1500));
        let grown = below(bounds(&w, &w.game_bar.card));
        assert!(grown > end + 14.0, "{end} to {grown}");
        let (_, y) = w.map.camera().to_screen(middle, size);
        assert!(w.map.is_in_view(part) && y > grown, "the answer is still on the map");
        // The clicked place and its flag are in a row, the right ones below it.
        let (clicked, asked) = (bounds(&w, &w.game_bar.clicked), bounds(&w, &w.game_bar.asked));
        assert!(clicked.y() + clicked.height() < asked.y());

        w.start_game(Setup { lives: Some(1), ..flags });
        miss();
        wait(|| false, Duration::from_millis(500));
        let text: gtk::Label = find(w.result.root.upcast_ref()).unwrap();
        // The capital belongs to the sentence above it.
        let next = text.next_sibling().and_downcast::<gtk::Label>();
        let text = next.filter(|next| next.label().starts_with("Capital: "));
        let text = text.expect("the capital is right below");
        let flag = text.next_sibling().unwrap();
        let picture: gtk::Picture = find(&flag).unwrap();
        is_grouped(text.upcast_ref(), picture.upcast_ref(), &flag.next_sibling().unwrap());
        w.leave_game();
        w.window.destroy();
    }

    /// Run with `GSETTINGS_BACKEND=memory`, or it changes the user's best scores.
    #[gtk::test]
    #[ignore = "needs a display"]
    fn mistakes_can_be_practised() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        let w = open("Mistakes");
        w.window.present();
        let s = Duration::from_secs;
        assert!(wait(|| w.atlas.borrow().is_some(), s(20)), "the world loads");
        let judge = |is_right: bool| {
            let verdict = {
                let mut round = w.round.borrow_mut();
                let game = &mut round.as_mut().unwrap().game;
                let asked = game.question().unwrap().thing;
                let click = atlas_core::spatial::Click { on: Some(asked), reach: vec![asked] };
                if is_right { game.judge(&click) } else { game.run_out() }
            };
            w.follow(verdict);
        };
        w.start_game(settings::game(&w.learner().settings));
        assert!(wait(|| w.is_asking(), s(20)), "the game starts");
        let missed = w.round.borrow().as_ref().unwrap().game.question().unwrap().id.clone();
        judge(false);
        assert!(!w.is_asking() && w.learner().notebook.progress().is_mistake(&missed));

        let mistakes = Setup { pick: Pick::Mistakes, ..settings::game(&w.learner().settings) };
        for _ in 0..3 {
            w.start_game(mistakes.clone());
            assert!(w.is_asking(), "it is still to be learnt");
            assert_eq!(w.round.borrow().as_ref().unwrap().game.total(), 1);
            judge(true);
        }
        let key = w.round.borrow().as_ref().unwrap().key.clone().unwrap();
        assert_eq!(settings::best(&w.learner().settings, &key).points, 0, "there is no best score");
        w.start_game(mistakes);
        assert!(!w.is_asking(), "nothing is left, so the last result stays");
        assert!(w.result.root.is_visible());
        w.leave_game();
        w.window.destroy();
    }

    /// Run with `GSETTINGS_BACKEND=memory`, or it changes the user's map.
    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_year_is_not_explained_in_a_game() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        let w = open("Year");
        w.window.present();
        let s = Duration::from_secs;
        assert!(wait(|| w.atlas.borrow().is_some(), s(20)), "the world loads");
        w.settings.set_int(settings::YEAR, 117).unwrap();
        settings::set_history(&w.settings, true);
        assert!(wait(|| is_shown(&w, 117), s(20)));
        w.start_game(Setup { year: Some(117), ..settings::game(&w.learner().settings) });
        assert!(wait(|| w.is_asking(), s(20)), "the game starts");
        assert_eq!(w.game_bar.year_text(), "AD 117 · Borders are estimates");
        for (year, text) in [(Some(1914), "1914"), (None, "")] {
            w.start_game(Setup { year, ..settings::game(&w.learner().settings) });
            assert!(wait(|| w.atlas.borrow().as_ref().unwrap().year() == year, s(20)));
            assert_eq!(w.game_bar.year_text(), text);
        }
        w.leave_game();
        w.window.destroy();
    }

    /// Run with `GSETTINGS_BACKEND=memory`, or it changes the user's best scores.
    #[gtk::test]
    #[ignore = "needs a display"]
    fn layers_are_out_of_reach_in_a_game() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        let w = open("Layers");
        w.window.present();
        let s = Duration::from_secs;
        assert!(wait(|| w.atlas.borrow().is_some(), s(20)), "the world loads");
        let is_open = || w.layers.popover().unwrap().is_visible();
        let is_enabled = || w.window.lookup_action("layers").unwrap().is_enabled();
        assert!(w.layers.is_visible() && is_enabled() && !is_open());
        WidgetExt::activate_action(&w.window, "win.layers", None).unwrap();
        assert!(wait(is_open, s(5)), "the action opens it");

        // Everything can be reached, however low the window is.
        let content = w.layers.popover().unwrap().child();
        let content = content.and_downcast::<gtk::ScrolledWindow>().unwrap();
        assert!(content.max_content_height() < w.map.height());
        assert_eq!(content.vscrollbar_policy(), gtk::PolicyType::Automatic);

        w.start_game(settings::game(&w.learner().settings));
        assert!(wait(|| w.is_asking(), s(20)), "the game starts");
        assert!(wait(|| !is_open(), s(5)), "it closes");
        assert!(!w.layers.is_visible() && !is_enabled());
        w.leave_game();
        assert!(w.layers.is_visible() && is_enabled());
        w.window.destroy();
    }

    fn find<T: IsA<gtk::Widget>>(of: &gtk::Widget) -> Option<T> {
        let children = std::iter::successors(of.first_child(), |child| child.next_sibling());
        of.downcast_ref().cloned().or_else(|| children.into_iter().find_map(|c| find(&c)))
    }

    /// Finds a row by its title.
    fn titled<T: IsA<adw::PreferencesRow> + IsA<gtk::Widget>>(
        of: &gtk::Widget,
        title: &str,
    ) -> Option<T> {
        let children = std::iter::successors(of.first_child(), |child| child.next_sibling());
        let found = of.downcast_ref::<T>().filter(|row| row.title() == title).cloned();
        found.or_else(|| children.into_iter().find_map(|c| titled(&c, title)))
    }

    /// Opens the list of a row and chooses from it, as the keyboard does.
    fn choose(row: &adw::ComboRow, position: u32) {
        ActionRowExt::activate(row);
        let popover: gtk::Popover = find(row.upcast_ref()).unwrap();
        let list: gtk::ListView = find(popover.upcast_ref()).unwrap();
        assert!(wait(|| list.is_mapped(), Duration::from_secs(5)), "the list opens");
        list.model().unwrap().select_item(position, true);
        list.emit_by_name::<()>("activate", &[&position]);
        assert!(wait(|| !list.is_mapped(), Duration::from_secs(5)), "the list closes");
        wait(|| false, Duration::from_millis(400));
        assert_eq!(row.selected(), position);
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_keyboard_can_type_a_custom_number() {
        let w = open("Custom");
        w.window.present();
        let s = Duration::from_secs;
        assert!(wait(|| w.atlas.borrow().is_some(), s(20)), "the world loads");
        w.choose_game();
        let dialog = w.window.visible_dialog().unwrap();
        assert!(wait(|| dialog.is_mapped(), s(5)));
        let row: adw::ComboRow = titled(dialog.upcast_ref(), "Number of Questions").unwrap();
        let entry: adw::EntryRow = titled(dialog.upcast_ref(), "Custom Number").unwrap();
        let rules: adw::ExpanderRow = titled(dialog.upcast_ref(), "Rules").unwrap();
        rules.set_expanded(true);
        assert!(wait(|| row.is_mapped(), s(5)));
        row.grab_focus();
        choose(&row, 5);
        let focus = || gtk::prelude::GtkWindowExt::focus(&w.window);
        // It moves there once nothing else is to be done, such as the end of an animation.
        let is_there = || focus().is_some_and(|focus| focus.is_ancestor(&entry));
        assert!(wait(is_there, s(5)), "{:?}", focus());
        wait(|| false, Duration::from_millis(500));
        assert!(is_there(), "it stays there");
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn details_take_the_focus_from_hidden_games() {
        let w = open_learn("HiddenGames");
        w.side.set_narrow(true);
        w.games.focus();
        let settle = || wait(|| false, Duration::from_millis(600));
        settle();
        for is_history in [false, true] {
            explore(&w, is_history);
            let is_old = || w.atlas.borrow().as_ref().unwrap().year().is_some();
            assert!(wait(|| is_old() == is_history, Duration::from_secs(20)));
            settle();
            w.click(Some(Hit::Place(atlas_core::model::PlaceId(0))));
            settle();
            let focus = gtk::prelude::GtkWindowExt::focus(&w.window).unwrap();
            assert!(
                focus.is_mapped() && focus.is_ancestor(&w.pane.root),
                "{is_history}: {focus:?}"
            );
            w.close();
            set_mode(&w, "learn");
            assert!(wait(|| !is_old() && has_games(&w), Duration::from_secs(20)));
            w.games.focus();
            settle();
        }
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn leaving_learn_calls_a_game_off() {
        use crate::learn_ui::Choice::Ready as One;
        let w = open_learn("CallOff");
        w.settings.set_string(settings::LIST, "un-members").unwrap();
        let list = || w.atlas.borrow().as_ref().unwrap().list;
        assert!(wait(|| list() == CountryList::UnMembers, Duration::from_secs(20)));
        w.games.row(One(Ready::Flags)).emit_by_name::<()>("activated", &[]);
        set_mode(&w, "explore");
        assert!(!wait(|| w.is_playing(), Duration::from_secs(4)), "the player went elsewhere");
        assert_eq!(list(), CountryList::UnMembers);
        assert!(w.games.root.is_sensitive());
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_change_begins_with_the_game_that_was_played() {
        let w = open_learn("Change");
        settings::set_game(&w.learner().settings, &Ready::Flags.setup());
        w.learner().notebook.note("find-places:FRA", false);
        w.play(Choice::Ready(Ready::Mistakes));
        assert!(wait(|| w.is_asking(), Duration::from_secs(20)), "the game starts");
        w.choose_game();
        let dialog = w.window.visible_dialog().unwrap();
        let pick: adw::ComboRow = titled(dialog.upcast_ref(), "Which Questions").unwrap();
        assert_eq!(Pick::ALL[pick.selected() as usize], Pick::Mistakes);
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn unfolded_rules_come_into_view() {
        rules_come_into_view("Unfold", true);
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn unfolded_rules_come_into_view_at_once() {
        rules_come_into_view("UnfoldAtOnce", false);
    }

    fn rules_come_into_view(app: &str, is_animated: bool) {
        let w = open_learn(app);
        gtk::Settings::default().unwrap().set_gtk_enable_animations(is_animated);
        w.choose_game();
        let dialog = w.window.visible_dialog().unwrap();
        assert!(wait(|| dialog.is_mapped(), Duration::from_secs(5)));
        wait(|| false, Duration::from_millis(600));
        let rules: adw::ExpanderRow = titled(dialog.upcast_ref(), "Rules").unwrap();
        rules.set_expanded(true);
        let last: adw::SwitchRow = titled(dialog.upcast_ref(), "Gray Out Guessed Places").unwrap();
        let scroll = rules.ancestor(gtk::ScrolledWindow::static_type()).unwrap();
        let is_in_view = || {
            let (top, end) = (rules.compute_bounds(&scroll), last.compute_bounds(&scroll));
            let (Some(top), Some(end)) = (top, end) else { return false };
            top.y() >= 0.0 && end.y() + end.height() <= scroll.height() as f32
        };
        // Before that, what is folded has a place in view.
        let folded = rules.height();
        assert!(wait(|| rules.height() > folded + 4 * last.height(), Duration::from_secs(5)));
        assert!(wait(is_in_view, Duration::from_secs(5)));
        wait(|| false, Duration::from_millis(600));
        assert!(wait(is_in_view, Duration::from_secs(5)), "it stays there");
        let scroll = scroll.downcast_ref::<gtk::ScrolledWindow>().unwrap().vadjustment();
        scroll.set_value(0.0);
        titled::<adw::ComboRow>(dialog.upcast_ref(), "Lives").unwrap().set_visible(false);
        wait(|| false, Duration::from_millis(300));
        assert_eq!(scroll.value(), 0.0, "the player has scrolled back");
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_rules_are_folded() {
        let w = open_learn("Rules");
        let s = Duration::from_secs;
        w.choose_game();
        let dialog = w.window.visible_dialog().unwrap();
        assert!(wait(|| dialog.is_mapped(), s(5)));
        let rules: adw::ExpanderRow = titled(dialog.upcast_ref(), "Rules").unwrap();
        assert!(!rules.is_expanded());
        assert_eq!(rules.subtitle(), "Usual rules");
        let lives: adw::ComboRow = titled(dialog.upcast_ref(), "Lives").unwrap();
        let limit: adw::ComboRow = titled(dialog.upcast_ref(), "Number of Questions").unwrap();
        let number: adw::EntryRow = titled(dialog.upcast_ref(), "Custom Number").unwrap();
        for row in [lives.upcast_ref::<gtk::Widget>(), limit.upcast_ref(), number.upcast_ref()] {
            assert!(row.is_ancestor(&rules));
        }
        let pick: adw::ComboRow = titled(dialog.upcast_ref(), "Which Questions").unwrap();
        assert!(!pick.is_ancestor(&rules));

        lives.set_selected(1);
        assert_eq!(rules.subtitle(), "3 lives");
        limit.set_selected(2);
        assert_eq!(rules.subtitle(), "20 questions · 3 lives");
        // What is missing cannot be folded away.
        limit.set_selected(5);
        number.set_text("");
        assert!(rules.is_expanded());
        rules.set_expanded(false);
        assert!(rules.is_expanded());
        number.set_text("7");
        rules.set_expanded(false);
        assert!(!rules.is_expanded());
        assert_eq!(rules.subtitle(), "7 questions · 3 lives");

        let own: adw::EntryRow = titled(dialog.upcast_ref(), "Number of Lives").unwrap();
        let repeat: adw::SwitchRow = titled(dialog.upcast_ref(), "Repeat Mistakes").unwrap();
        assert!(!own.is_visible() && !repeat.is_active());
        lives.set_selected(5);
        own.set_text("");
        assert!(own.is_visible() && rules.is_expanded());
        assert_eq!(rules.subtitle(), "Enter a number of lives");
        // Lives that mean nothing do not have to make sense.
        repeat.set_active(true);
        assert!(!lives.is_visible() && !own.is_visible());
        assert_eq!(rules.subtitle(), "7 questions · Mistakes are repeated");
        pick.set_selected(2);
        assert!(!repeat.is_visible() && !lives.is_visible());
        assert_eq!(rules.subtitle(), "7 questions");
        pick.set_selected(0);
        repeat.set_active(false);
        assert!(lives.is_visible() && own.is_visible());
        assert_eq!(lives.selected(), 5);
        lives.set_selected(4);
        assert_eq!(rules.subtitle(), "7 questions · Unlimited lives");
        w.window.destroy();
    }

    /// Run with `GSETTINGS_BACKEND=memory`, or it changes the user's map.
    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_keyboard_stays_where_a_list_is_chosen() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        let w = open("Focus");
        w.window.present();
        let s = Duration::from_secs;
        assert!(wait(|| w.atlas.borrow().is_some(), s(20)), "the world loads");
        w.open(Hit::Place(atlas_core::model::PlaceId(0)));
        assert!(w.side.is_open());
        w.layers.popup();
        let popover = w.layers.popover().unwrap();
        assert!(wait(|| popover.is_mapped(), s(5)));
        let row: adw::ComboRow = titled(popover.upcast_ref(), "Countries").unwrap();
        row.grab_focus();
        let is_there = || {
            let focus = gtk::prelude::GtkWindowExt::focus(&w.window);
            focus.is_some_and(|focus| focus == row || focus.is_ancestor(&row))
        };
        assert!(is_there());

        choose(&row, 2);
        assert!(is_there(), "after the choice");
        let is_loaded = || w.atlas.borrow().as_ref().unwrap().list == CountryList::UnStates;
        assert!(wait(is_loaded, s(20)), "the other map appears");
        wait(|| false, Duration::from_millis(500));
        assert!(popover.is_visible() && is_there(), "after the map has changed");
        w.window.destroy();
    }

    /// The one at the bottom and, in wide windows, the one in the top bar.
    fn switchers(w: &Window) -> Vec<adw::ToggleGroup> {
        fn collect(of: &gtk::Widget, found: &mut Vec<adw::ToggleGroup>) {
            let group = of.downcast_ref::<adw::ToggleGroup>();
            // Learn has another one, for the topic.
            found.extend(group.filter(|g| g.toggle_by_name("explore").is_some()).cloned());
            let children = std::iter::successors(of.first_child(), |child| child.next_sibling());
            children.for_each(|child| collect(&child, found));
        }
        let mut found = vec![];
        collect(w.window.upcast_ref(), &mut found);
        assert!(!found.is_empty());
        found
    }

    /// Where the countries of Europe are.
    fn europe() -> Setup {
        let continents = vec![atlas_core::continents::Continent::Europe];
        Setup { continents, ..Ready::World.setup() }
    }

    fn set_mode(w: &Window, id: &str) {
        WidgetExt::activate_action(&w.window, "win.mode", Some(&id.to_variant())).unwrap();
    }

    /// Goes to Explore, with old maps or without.
    fn explore(w: &Window, is_history: bool) {
        set_mode(w, "explore");
        w.history.set_active(is_history);
    }

    /// Run with `GSETTINGS_BACKEND=memory`, or it changes the user's map.
    #[gtk::test]
    #[ignore = "needs a display"]
    fn modes_show_their_map() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        let w = open("Modes");
        w.window.present();
        let s = Duration::from_secs;
        assert!(wait(|| w.atlas.borrow().is_some(), s(20)), "the world loads");
        let popover = w.layers.popover().unwrap();
        let shown = |title: &str| {
            let row: adw::PreferencesRow = titled(popover.upcast_ref(), title).unwrap();
            row.get_visible()
        };
        let rows =
            || ["Countries", "Disputed Areas", "Conflict Areas", "Today's Borders"].map(shown);
        assert_eq!(rows(), [true, true, true, false]);
        w.open(Hit::Place(atlas_core::model::PlaceId(0)));

        w.history.set_active(true);
        assert_eq!(rows(), [false, false, false, true], "at once");
        assert!(wait(|| is_shown(&w, 1914), s(20)));
        assert!(!w.side.is_open(), "the pane closes");
        w.settings.set_int(settings::YEAR, 117).unwrap();
        assert!(wait(|| is_shown(&w, 117), s(20)));

        w.history.set_active(false);
        assert!(wait(|| !is_shown(&w, 117), s(20)));
        assert_eq!(rows(), [true, true, true, false]);
        w.history.set_active(true);
        assert!(wait(|| is_shown(&w, 117), s(20)), "the last year");
        set_mode(&w, "learn");
        assert!(wait(|| !is_shown(&w, 117), s(20)), "today's map");
        assert!(
            !w.history.is_visible() && !w.window.lookup_action("history").unwrap().is_enabled()
        );
        set_mode(&w, "history");
        assert_eq!(settings::mode(&w.settings), Mode::Learn, "there is no such mode");
        set_mode(&w, "explore");
        assert!(w.history.is_visible() && w.history.is_active(), "still on");
        assert!(wait(|| is_shown(&w, 117), s(20)));
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn details_show_the_flag_and_capital_of_an_old_state() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        let w = open("OldFacts");
        w.window.present();
        let s = Duration::from_secs;
        assert!(wait(|| w.atlas.borrow().is_some(), s(20)), "the world loads");
        w.history.set_active(true);
        // The state, its flag and its texts.
        let expected = [
            (1880, "British Raj", 1, vec!["Calcutta"]),
            (1989, "Federal Republic of Germany", 1, vec!["Bonn"]),
            (1815, "Maratha Empire", 1, vec!["Date uncertain"]),
            (1815, "Qing Dynasty", 0, vec!["Beijing"]),
        ];
        for (year, name, flags, texts) in expected {
            w.settings.set_int(settings::YEAR, year).unwrap();
            assert!(wait(|| is_shown(&w, year), s(20)));
            let id = {
                let atlas = w.atlas.borrow().clone().unwrap();
                atlas.world.places.iter().find(|p| p.name == name).expect(name).id
            };
            w.open(Hit::Place(id));
            wait(|| false, s(2));
            let (pictures, shown) = shown_in(w.pane.root.upcast_ref());
            assert_eq!(pictures, flags, "{name}");
            for text in texts {
                assert!(shown.iter().any(|t| t == text), "{text} in {shown:?}");
            }
        }
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_last_mode_wins() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        let w = open("LastMode");
        w.window.present();
        let s = Duration::from_secs;
        assert!(wait(|| w.atlas.borrow().is_some(), s(20)), "the world loads");
        for is_on in [true, false, true] {
            w.history.set_active(is_on);
        }
        set_mode(&w, "learn");
        wait(|| false, s(3));
        assert_eq!(w.atlas.borrow().as_ref().unwrap().year(), None);
        for switcher in switchers(&w) {
            assert_eq!(switcher.active_name().as_deref(), Some("learn"));
        }
        assert!(w.settings.boolean(settings::HISTORY));
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn modes_are_out_of_reach_in_a_game() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        let w = open("GameMode");
        w.window.present();
        let s = Duration::from_secs;
        assert!(wait(|| w.atlas.borrow().is_some(), s(20)), "the world loads");
        let is_enabled = || w.window.lookup_action("mode").unwrap().is_enabled();
        let is_shown = || switchers(&w).iter().any(|switcher| switcher.is_mapped());
        assert!(is_enabled() && wait(is_shown, s(5)));
        w.start_game(Setup { year: Some(1914), ..settings::game(&w.learner().settings) });
        assert!(wait(|| w.is_asking(), s(20)), "the game starts");
        assert!(wait(|| !is_shown(), s(5)) && !is_enabled());
        w.leave_game();
        assert!(wait(is_shown, s(5)) && is_enabled());
        let shown = || w.atlas.borrow().as_ref().unwrap().year();
        assert!(wait(|| shown().is_none(), s(20)), "today's map comes back");
        assert_eq!(settings::mode(&w.settings), Mode::Explore);
        w.window.destroy();
    }

    fn press(w: &gtk::Box, key: gdk::Key) -> bool {
        let controllers = w.observe_controllers();
        let mut keys =
            (0..controllers.n_items()).filter_map(|i| controllers.item(i)?.downcast().ok());
        let args = (key.into_glib(), 0_u32, gdk::ModifierType::empty());
        keys.any(|keys: gtk::EventControllerKey| {
            keys.emit_by_name::<bool>("key-pressed", &[&args.0, &args.1, &args.2])
        })
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_timeline_chooses_the_year() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        let w = open("Timeline");
        w.window.present();
        let s = Duration::from_secs;
        assert!(wait(|| w.atlas.borrow().is_some(), s(20)), "the world loads");
        assert!(!w.timeline.root.is_visible());
        explore(&w, true);
        assert!(w.timeline.root.is_visible(), "at once");
        assert_eq!(w.timeline.active(), Some(1914));
        assert!(wait(|| is_shown(&w, 1914), s(20)));
        let first = "1914 Before the First World War";
        assert_eq!(w.timeline.explained(), first);

        // Nothing on the map is in the way of a click.
        assert!(wait(|| w.timeline.stop(1989).width() > 0, s(5)));
        wait(|| false, Duration::from_millis(300));
        for year in atlas_core::history::YEARS {
            let stop = w.timeline.stop(year);
            let middle =
                gtk::graphene::Point::new(stop.width() as f32 / 2.0, stop.height() as f32 / 2.0);
            let at = stop.compute_point(&w.window, &middle).unwrap();
            let hit = w.window.pick(at.x().into(), at.y().into(), gtk::PickFlags::DEFAULT).unwrap();
            assert!(hit == *stop || hit.is_ancestor(stop), "{hit:?} is above {year}");
        }
        let pointer = |year| {
            let controllers = w.timeline.stop(year).observe_controllers();
            let mut all =
                (0..controllers.n_items()).filter_map(|i| controllers.item(i)?.downcast().ok());
            all.next().unwrap()
        };
        let motion: gtk::EventControllerMotion = pointer(1938);
        motion.emit_by_name::<()>("enter", &[&1.0, &1.0]);
        assert_eq!(w.timeline.explained(), "1938 Before the Second World War");
        motion.emit_by_name::<()>("leave", &[]);
        assert_eq!(w.timeline.explained(), first);
        let motion: gtk::EventControllerMotion = pointer(1914);
        motion.emit_by_name::<()>("enter", &[&1.0, &1.0]);
        assert_eq!(w.timeline.explained(), first);
        w.timeline.stop(1938).emit_clicked();
        assert_eq!(settings::history_year(&w.settings), 1938);
        assert!(wait(|| is_shown(&w, 1938), s(20)));
        w.settings.set_int(settings::YEAR, 1650).unwrap();
        let estimated = "1650 After the Thirty Years' War · Borders are estimates";
        assert_eq!(w.timeline.explained(), estimated);
        w.settings.set_int(settings::YEAR, 800).unwrap();
        assert_eq!(w.timeline.active(), Some(800));
        // Tab goes from the map to the timeline, where only the chosen year is a stop of it.
        w.map.grab_focus();
        let focus = || gtk::prelude::GtkWindowExt::focus(&w.window);
        let mut reached = vec![];
        for _ in 0..30 {
            w.window.child_focus(gtk::DirectionType::TabForward);
            reached.extend(
                atlas_core::history::YEARS
                    .into_iter()
                    .filter(|year| focus().is_some_and(|focus| focus == *w.timeline.stop(*year))),
            );
        }
        reached.dedup();
        assert_eq!(reached, [800]);
        w.timeline.stop(800).grab_focus();
        for (key, year) in [
            (gdk::Key::Left, 565),
            (gdk::Key::Right, 800),
            (gdk::Key::End, 1989),
            (gdk::Key::Right, 1989),
            (gdk::Key::Home, -1250),
        ] {
            assert!(press(&w.timeline.stops, key), "it does not reach the map");
            assert_eq!(w.timeline.active(), Some(year));
            assert!(w.timeline.stop(year).is_focus());
        }

        w.start_game(settings::game(&w.learner().settings));
        assert!(wait(|| w.is_asking(), s(20)), "the game starts");
        assert!(!w.timeline.root.is_visible());
        w.leave_game();
        assert!(w.timeline.root.is_visible());
        w.history.set_active(false);
        assert!(!w.timeline.root.is_visible());
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn only_the_last_year_is_loaded() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        let w = open("Steps");
        w.settings.set_int(settings::YEAR, -1250).unwrap();
        settings::set_history(&w.settings, true);
        w.window.present();
        let s = Duration::from_secs;
        assert!(wait(|| is_shown(&w, -1250), s(20)), "the world loads");
        let before = w.loads.get();
        for _ in 0..14 {
            press(&w.timeline.stops, gdk::Key::Right);
            wait(|| false, Duration::from_millis(10));
        }
        assert!(wait(|| is_shown(&w, 1989), s(20)));
        assert!(w.loads.get() - before <= 3, "{} loads", w.loads.get() - before);
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn stepping_away_and_back_shows_the_year() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        let w = open("Back");
        settings::set_history(&w.settings, true);
        w.window.present();
        assert!(wait(|| is_shown(&w, 1914), Duration::from_secs(20)), "the world loads");
        for gap in [40, 85, 100, 115, 130, 160, 250] {
            press(&w.timeline.stops, gdk::Key::Right);
            wait(|| false, Duration::from_millis(gap));
            press(&w.timeline.stops, gdk::Key::Left);
            wait(|| false, Duration::from_millis(1500));
            assert!(is_shown(&w, 1914), "after {gap} ms");
        }
        w.window.destroy();
    }

    /// Opens a window in Learn, and waits for its world.
    fn open_learn(app: &str) -> Rc<Window> {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        let w = open(app);
        w.window.present();
        assert!(wait(|| w.atlas.borrow().is_some(), Duration::from_secs(20)), "the world loads");
        set_mode(&w, "learn");
        wait(|| false, Duration::from_millis(800));
        w
    }

    /// Changes the size of the window and waits until everything has its place.
    fn resize(w: &Window, width: i32, height: i32) {
        let is_there = || (w.window.width(), w.window.height()) == (width, height);
        // A request can get lost while the window is still being laid out.
        for _ in 0..10 {
            w.window.set_default_size(width, height);
            w.window.queue_resize();
            if wait(is_there, Duration::from_millis(500)) {
                break;
            }
        }
        assert!(is_there(), "{} × {}", w.window.width(), w.window.height());
        wait(|| false, Duration::from_millis(600));
    }

    fn bounds(w: &Window, of: &impl IsA<gtk::Widget>) -> gtk::graphene::Rect {
        of.compute_bounds(&w.window).unwrap()
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn controls_do_not_overlap() {
        let w = open_learn("Overlap");
        for (width, height) in [(1280, 720), (721, 500), (360, 300)] {
            resize(&w, width, height);
            for (mode, is_history) in [("explore", false), ("explore", true), ("learn", true)] {
                set_mode(&w, mode);
                w.history.set_active(is_history);
                let year = settings::year(&w.settings);
                let is_there = || w.atlas.borrow().as_ref().unwrap().year() == year;
                assert!(wait(is_there, Duration::from_secs(20)));
                if w.side.is_narrow() {
                    w.side.set_open(false);
                }
                wait(|| false, Duration::from_millis(500));
                let window = gtk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
                let all: [&gtk::Widget; 9] = [
                    w.search.button.upcast_ref(),
                    w.history.upcast_ref(),
                    &w.handle.child().unwrap(),
                    w.layers.upcast_ref(),
                    w.games_button.upcast_ref(),
                    &w.corners[1].last_child().unwrap(),
                    w.timeline.root.upcast_ref(),
                    w.legend.root.upcast_ref(),
                    w.progress.root.upcast_ref(),
                ];
                let shown = all.into_iter().enumerate().filter(|(_, c)| c.is_mapped());
                let shown: Vec<_> = shown.map(|(i, control)| (i, bounds(&w, control))).collect();
                assert!(shown.len() >= 3, "{shown:?}");
                for (n, (i, control)) in shown.iter().enumerate() {
                    assert!(window.contains_rect(control), "{mode} {width}: {i} {control:?}");
                    for (j, other) in &shown[..n] {
                        let meet = control.intersection(other);
                        assert!(meet.is_none(), "{mode} {is_history} {width}: {i} meets {j}");
                    }
                }
                let screen = w.map.screen();
                assert!(screen.covered.top >= bounds(&w, &w.layers).height(), "{screen:?}");
                assert!(screen.covered.top + screen.covered.bottom < height as f32);
            }
        }
        w.window.destroy();
    }

    /// Starts a game about flags with everything that can be shown around it.
    fn play_flags(w: &Rc<Window>) {
        let setup = Setup { lives: Some(3), seconds: Some(600), ..Ready::Flags.setup() };
        w.start_game(setup);
        assert!(wait(|| w.is_asking(), Duration::from_secs(20)), "the game starts");
        wait(|| false, Duration::from_millis(500));
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_question_fits() {
        let w = open_learn("QuestionFits");
        resize(&w, 360, 300);
        play_flags(&w);
        let long = "Saint Helena, Ascension and Tristan da Cunha".to_string();
        let atlas = w.atlas.borrow().clone().unwrap();
        let place = atlas.world.places.iter().find(|place| place.flag().is_some()).unwrap();
        let profile = || Profile {
            name: long.clone(),
            capital: Some("Edinburgh of the Seven Seas".into()),
            ..Profile::of(place, lesson_flag_size(false))
        };
        w.game_bar.teach(&Mistake::new(Some(profile()), profile(), Topic::Flag));
        question_fits(&w, 5);
        w.leave_game();

        // The longest names of subdivisions, which need not belong together.
        let all = store::load_units(atlas_core::project::Projection::EqualEarth, None).unwrap();
        let longest = |names: Vec<&str>| {
            names.into_iter().max_by_key(|name| name.chars().count()).unwrap().to_string()
        };
        let places = &all.world.places;
        let unit = longest(places.iter().map(|place| &place.name[..]).collect());
        let capital = longest(places.iter().filter_map(|place| place.capital()).collect());
        let countries = &all.world.parts.as_ref().unwrap().countries.places;
        let country = longest(countries.iter().map(|place| &place.name[..]).collect());
        start(&w, Setup { lives: Some(3), seconds: Some(600), ..units_of("SVN") });
        let mut question = w.round.borrow().as_ref().unwrap().game.question().unwrap().clone();
        question.prompt =
            atlas_core::game::Prompt::Unit { name: unit.clone(), country: Some(country.clone()) };
        w.game_bar.ask(&question, &unit);
        question_fits(&w, 5);
        let profile = || Profile {
            capital: Some(capital.clone()),
            ..Profile::named(&format!("{unit}, {country}"))
        };
        w.game_bar.teach(&Mistake::new(Some(profile()), profile(), Topic::Subdivision));
        question_fits(&w, 7);
        w.leave_game();
        w.window.destroy();
    }

    /// Checks that nothing around the map is cut off at 360 × 300. There are at least so many labels.
    fn question_fits(w: &Window, least: usize) {
        wait(|| false, Duration::from_millis(500));
        let window = gtk::graphene::Rect::new(0.0, 0.0, 360.0, 300.0);
        let parts: [&gtk::Widget; 3] = [
            w.game_bar.card.upcast_ref(),
            w.game_bar.quit.upcast_ref(),
            w.game_bar.status.upcast_ref(),
        ];
        for (i, part) in parts.into_iter().enumerate() {
            let place = bounds(w, part);
            assert!(window.contains_rect(&place), "{i}: {place:?}");
            for other in &parts[..i] {
                assert!(place.intersection(&bounds(w, *other)).is_none(), "{i}: {place:?}");
            }
        }
        fn labels(of: &gtk::Widget, found: &mut Vec<gtk::Label>) {
            found.extend(of.downcast_ref::<gtk::Label>().filter(|l| l.is_mapped()).cloned());
            let children = std::iter::successors(of.first_child(), |child| child.next_sibling());
            children.for_each(|child| labels(&child, found));
        }
        let mut found = vec![];
        parts.into_iter().for_each(|part| labels(part, &mut found));
        assert!(found.len() >= least, "{} labels", found.len());
        for label in found {
            let is_whole = label.layout().pixel_size().1 <= label.height();
            assert!(!label.layout().is_ellipsized() && is_whole, "{} is cut off", label.label());
        }
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn nothing_covers_the_result() {
        let w = open_learn("FreeResult");
        for (width, height) in [(1280, 720), (360, 300)] {
            resize(&w, width, height);
            w.start_game(Setup { lives: Some(1), seconds: Some(600), ..Ready::Flags.setup() });
            assert!(wait(|| w.is_asking(), Duration::from_secs(20)));
            let atlas = w.atlas.borrow().clone().unwrap();
            let verdict = {
                let mut round = w.round.borrow_mut();
                let game = &mut round.as_mut().unwrap().game;
                let answers = game.question().unwrap().answers.clone();
                let known = |p: &&atlas_core::model::Place| {
                    let thing = Thing::Place(p.id);
                    let has_facts = p.flag().is_some() && p.capital().is_some();
                    has_facts && game.mark(thing) == Mark::Open && !answers.contains(&thing)
                };
                let wrong = Thing::Place(atlas.world.places.iter().find(known).unwrap().id);
                game.judge(&atlas_core::spatial::Click { on: Some(wrong), reach: vec![wrong] })
            };
            w.follow(verdict);
            assert!(wait(|| w.result.root.is_mapped(), Duration::from_secs(10)));
            wait(|| false, Duration::from_millis(500)); // Until everything has its place.
            let result = bounds(&w, &w.result.root);
            let window = gtk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
            assert!(window.contains_rect(&result), "{result:?}");
            for button in [&w.result.again, &w.result.change, &w.result.close] {
                let button = bounds(&w, button);
                assert!(result.contains_rect(&button), "{button:?} in {result:?}");
            }
            let bar = &w.game_bar;
            let parts: [&gtk::Widget; 3] =
                [bar.card.upcast_ref(), bar.quit.upcast_ref(), bar.status.upcast_ref()];
            assert!(parts.iter().all(|part| !part.is_mapped()), "the result says it all");
            w.result.again.emit_clicked();
            assert!(wait(|| w.is_asking(), Duration::from_secs(20)));
            assert!(wait(|| parts.iter().all(|part| part.is_mapped()), Duration::from_secs(5)));
            w.leave_game();
        }
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn wide_flags_are_in_the_middle() {
        let w = open_learn("WideFlag");
        resize(&w, 1280, 720);
        play_flags(&w);
        let atlas = w.atlas.borrow().clone().unwrap();
        let qatar = atlas.world.places.iter().find(|place| place.key == "QAT").unwrap();
        let mut question = w.round.borrow().as_ref().unwrap().game.question().unwrap().clone();
        question.prompt = atlas_core::game::Prompt::Flag(qatar.flag().unwrap().to_vec());
        w.game_bar.ask(&question, &qatar.name);
        wait(|| false, Duration::from_millis(500));
        let [card, flag] = w.game_bar.flag_bounds(&w.window);
        assert!((card.center().y() - flag.center().y()).abs() < 4.0, "{flag:?} in {card:?}");
        w.leave_game();
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn flags_are_large() {
        let w = open_learn("LargeFlags");
        for (width, height, high) in [(1280, 720, 120), (360, 300, 72)] {
            resize(&w, width, height);
            play_flags(&w);
            let is_large = |(wide, tall)| tall == high || wide == 2 * high;
            assert!(is_large(w.game_bar.flag_size()), "{:?}", w.game_bar.flag_size());
            if width == 1280 {
                // The same question in a window that becomes narrow.
                resize(&w, 360, 300);
                let (wide, tall) = w.game_bar.flag_size();
                assert!(tall == 72 || wide == 144, "{wide} × {tall}");
            }
            w.leave_game();
            assert!(wait(|| !w.is_playing(), Duration::from_secs(5)));
        }
        w.window.destroy();
    }

    /// Libadwaita gives dialogs style classes of its own, which must not fill what surrounds the form.
    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_map_is_seen_behind_the_menu() {
        let w = open_learn("BehindMenu");
        w.choose_game();
        let dialog = w.window.visible_dialog().unwrap();
        assert!(wait(|| dialog.is_mapped(), Duration::from_secs(5)));
        wait(|| false, Duration::from_millis(800));
        let (width, height) = (dialog.width(), dialog.height());
        let snapshot = gtk::Snapshot::new();
        let paintable = gtk::WidgetPaintable::new(Some(&dialog));
        paintable.snapshot(&snapshot, width.into(), height.into());
        let area = gtk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
        let node = snapshot.to_node().unwrap();
        let picture = w.window.renderer().unwrap().render_texture(&node, Some(&area));
        let row = picture.width() as usize * 4;
        let mut pixels = vec![0; row * picture.height() as usize];
        picture.download(&mut pixels, row);
        let alpha = pixels[row * (picture.height() as usize / 2) + 4 * 4 + 3];
        assert!(alpha < 255, "nothing can be seen through the edge of the dialog");
        dialog.force_close();
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn only_flags_make_the_question_high() {
        use atlas_core::game::Prompt;
        let w = open_learn("MixedQuestions");
        let height = || {
            wait(|| false, Duration::from_millis(300));
            bounds(&w, &w.game_bar.card).height()
        };
        let start = |topics: Vec<Topic>| {
            w.start_game(Setup { topics, lives: None, ..Ready::World.setup() });
            assert!(wait(|| w.is_asking(), Duration::from_secs(20)), "the game starts");
        };
        let atlas = w.atlas.borrow().clone().unwrap();
        let france = atlas.world.places.iter().find(|place| place.key == "FRA").unwrap();
        let ask = |prompt: Prompt| {
            let mut question = w.round.borrow().as_ref().unwrap().game.question().unwrap().clone();
            question.prompt = prompt;
            w.game_bar.ask(&question, &france.name);
        };
        let name = || Prompt::Name(france.name.to_string());
        let flag = || Prompt::Flag(france.flag().unwrap().to_vec());

        start(vec![Topic::Location]);
        ask(name());
        let usual = height();
        start(vec![Topic::Location, Topic::Flag]);
        ask(name());
        let covered = || {
            w.game_top.set(0);
            w.fit_question();
            w.game_top.get()
        };
        assert_eq!(height(), usual, "as in a game without flags");
        ask(flag());
        let high = height();
        assert!(high > usual + 40.0, "{high} and {usual}");
        ask(name());
        assert_eq!(height(), usual, "after a flag");
        assert!(covered() as f32 > high, "the world stays clear of flags that come later");
        w.leave_game();
        w.window.destroy();
    }

    /// Themes of users win over the style sheet of the program, and some take the padding from everything.
    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_status_keeps_its_padding_in_any_theme() {
        let w = open_learn("StatusPadding");
        let css = gtk::CssProvider::new();
        css.load_from_string("* { padding: 0; }");
        let display = gtk::prelude::WidgetExt::display(&w.window);
        let priority = gtk::STYLE_PROVIDER_PRIORITY_USER;
        gtk::style_context_add_provider_for_display(&display, &css, priority);
        play_flags(&w);
        let status = &w.game_bar.status;
        let (texts, all) = (bounds(&w, &status.first_child().unwrap()), bounds(&w, status));
        gtk::style_context_remove_provider_for_display(&display, &css);
        let beside = texts.x() - all.x();
        let above = texts.y() - all.y();
        let end = all.x() + all.width() - texts.x() - texts.width();
        assert!(beside >= 14.0 && end >= 14.0 && above >= 8.0, "{texts:?} in {all:?}");
        w.leave_game();
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn panels_and_choices_keep_their_padding_in_any_theme() {
        let w = open_learn("AnyTheme");
        let css = gtk::CssProvider::new();
        css.load_from_string("* { padding: 0; }");
        let display = gtk::prelude::WidgetExt::display(&w.window);
        let priority = gtk::STYLE_PROVIDER_PRIORITY_USER;
        gtk::style_context_add_provider_for_display(&display, &css, priority);
        let pause = || wait(|| false, Duration::from_millis(500));
        // The room to the left, above and below.
        let room = |part: &gtk::Widget, all: &gtk::Widget| {
            let (part, all) = (bounds(&w, part), bounds(&w, all));
            let below = all.y() + all.height() - part.y() - part.height();
            (part.x() - all.x(), part.y() - all.y(), below)
        };
        pause();
        let progress: &gtk::Widget = w.progress.root.upcast_ref();
        let (_, above, _) = room(&progress.first_child().unwrap(), progress);
        let (_, _, below) = room(&progress.last_child().unwrap(), progress);
        let in_progress = (above, below);

        w.choose_game();
        let dialog = w.window.visible_dialog().unwrap();
        assert!(wait(|| dialog.is_mapped(), Duration::from_secs(5)));
        pause();
        fn choice(of: &gtk::Widget) -> Option<gtk::Widget> {
            if of.has_css_class("choice") {
                return Some(of.clone());
            }
            std::iter::successors(of.first_child(), |child| child.next_sibling())
                .find_map(|child| choice(&child))
        }
        let button = choice(dialog.upcast_ref()).unwrap();
        let in_choice = room(&button.first_child().unwrap(), &button);
        dialog.force_close();

        explore(&w, true);
        assert!(wait(|| w.timeline.root.is_mapped(), Duration::from_secs(20)));
        pause();
        let timeline: &gtk::Widget = w.timeline.root.upcast_ref();
        let in_timeline = room(&timeline.first_child().unwrap(), timeline);
        let stop = w.timeline.stop(1914);
        let in_stop = room(&stop.first_child().unwrap(), stop.upcast_ref());

        let legend: &gtk::Widget = w.legend.root.upcast_ref();
        w.legend.explain(atlas_core::spatial::Areas { conflicts: true, disputes: false });
        pause();
        let in_legend = room(&legend.first_child().unwrap(), legend);
        gtk::style_context_remove_provider_for_display(&display, &css);

        assert!(in_progress.0 >= 8.0 && in_progress.1 >= 5.0, "progress: {in_progress:?}");
        assert!(in_choice.0 >= 8.0, "choice: {in_choice:?}");
        let (left, above, below) = in_timeline;
        assert!(left >= 8.0 && above >= 6.0 && below >= 6.0, "timeline: {in_timeline:?}");
        assert!(in_stop.1 >= 6.0 && in_stop.2 >= 6.0, "stop: {in_stop:?}");
        assert!(in_legend.1 >= 5.0 && in_legend.2 >= 5.0, "legend: {in_legend:?}");
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_map_does_not_move_when_a_mistake_is_explained() {
        let w = open_learn("Still");
        resize(&w, 1280, 720);
        play_flags(&w);
        let before = w.map.screen();
        assert!(before.covered.top > 120.0, "below the flag: {before:?}");
        let verdict = w.round.borrow_mut().as_mut().unwrap().game.run_out();
        w.follow(verdict);
        wait(|| false, Duration::from_millis(500));
        assert_eq!(w.map.screen(), before);
        w.leave_game();
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_pane_covers_no_control() {
        let w = open_state("PaneRoom", 1914, "French Third Republic");
        for (width, height) in [(1280, 720), (360, 300)] {
            resize(&w, width, height);
            assert!(w.side.is_open());
            assert_eq!(w.side.is_narrow(), width == 360);
            let pane = bounds(&w, &w.side.root);
            assert!(pane.height() >= 100.0, "{pane:?}");
            let window = gtk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
            assert!(window.contains_rect(&pane), "{pane:?}");
            let switcher = w.handle.child().unwrap();
            let mut controls: Vec<&gtk::Widget> =
                vec![w.history.upcast_ref(), w.layers.upcast_ref(), &switcher];
            if width > 360 {
                controls.push(w.timeline.root.upcast_ref()); // In narrow windows, the pane is above it.
            }
            for control in controls {
                let control = bounds(&w, control);
                assert!(pane.intersection(&control).is_none(), "{pane:?} covers {control:?}");
            }
            // All of the timeline is there, also if its texts need two lines.
            let content = w.timeline.root.child().unwrap();
            let size = bounds(&w, &w.timeline.root); // With the margins of the content, as it is measured.
            let least = content.measure(gtk::Orientation::Vertical, size.width() as i32).0;
            assert!(size.height() >= least as f32, "{size:?} of {least}");
        }
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_world_moves_beside_the_pane() {
        let w = open_state("Beside", 1914, "French Third Republic");
        w.close();
        resize(&w, 1280, 720);
        let first = w.map.camera();
        let middle = || w.map.camera().to_screen([0.0, 0.0], w.map.size());
        assert!((middle().0 - 640.0).abs() < 1.0);
        let timeline = bounds(&w, &w.timeline.root).y() - bounds(&w, &w.map).y();
        let south = -first.projection.extent()[1];
        assert!(first.to_screen([0.0, south], w.map.size()).1 < timeline, "above the timeline");
        w.select(Hit::Place(atlas_core::model::PlaceId(0)));
        wait(|| false, Duration::from_millis(600));
        assert!(middle().0 < bounds(&w, &w.side.root).x() / 2.0 + 1.0, "{:?}", middle());
        w.close();
        wait(|| false, Duration::from_millis(600));
        assert_eq!(w.map.camera(), first);
        w.window.destroy();
    }

    /// Whether the games are beside the map or over it.
    fn has_games(w: &Window) -> bool {
        w.side.is_open() && w.games.root.is_mapped()
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn learn_shows_the_games() {
        let w = open_learn("Learn");
        let is_enabled = |name: &str| w.window.lookup_action(name).unwrap().is_enabled();
        assert!(wait(|| has_games(&w), Duration::from_secs(5)));
        assert!(!w.layers.is_visible() && !w.search.button.is_visible());
        assert!(!is_enabled("layers") && !is_enabled("search") && is_enabled("mode"));
        use crate::learn_ui::Choice::Ready as One;
        assert!(!w.games.row(One(Ready::Mistakes)).is_visible(), "there are none");
        assert_eq!(w.games.entries(), Vec::<String>::new(), "nothing was played");
        assert!(!w.games.has_heading());
        assert!(w.games.row(One(Ready::World)).is_visible());
        let atlas = w.atlas.borrow().clone().unwrap();
        w.click(Some(Hit::Place(atlas_core::model::PlaceId(0))));
        assert!(w.map.selected().is_none() && has_games(&w), "a click on the map selects nothing");

        explore(&w, true);
        assert!(wait(|| is_shown(&w, 1914), Duration::from_secs(20)));
        assert!(!w.side.is_open() && w.layers.is_visible());
        set_mode(&w, "learn");
        assert!(!w.timeline.root.is_visible());
        let is_today = || w.atlas.borrow().as_ref().is_some_and(|atlas| atlas.year().is_none());
        assert!(wait(is_today, Duration::from_secs(20)));
        assert!(wait(|| has_games(&w), Duration::from_secs(5)));

        set_mode(&w, "explore");
        assert!(!w.side.is_open());
        assert!(is_enabled("layers") && is_enabled("search") && w.search.button.is_visible());
        w.click(Some(Hit::Place(atlas.world.places[0].id)));
        assert!(wait(|| w.pane.root.is_mapped(), Duration::from_secs(5)), "its details");
        set_mode(&w, "learn");
        assert!(wait(|| has_games(&w), Duration::from_secs(5)), "instead of the details");
        assert!(w.map.selected().is_none());
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_games_stay_open() {
        let w = open_learn("StayOpen");
        w.settings.set_string(settings::LIST, "un-members").unwrap();
        let is_loaded = || w.atlas.borrow().as_ref().unwrap().list == CountryList::UnMembers;
        assert!(wait(is_loaded, Duration::from_secs(20)));
        wait(|| false, Duration::from_millis(500));
        assert!(has_games(&w));
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_side_follows_the_width() {
        let w = open_learn("Side");
        let settle = || wait(|| false, Duration::from_millis(600));
        assert!(!w.games.close.is_visible() && !w.games_button.is_visible());
        w.side.set_narrow(true);
        settle();
        assert!(has_games(&w) && w.games.close.is_visible(), "over the map");
        w.games.close.emit_clicked();
        settle();
        assert!(!w.side.is_open() && w.games_button.is_visible());
        assert!(w.games_button.is_focus());
        w.games_button.emit_clicked();
        settle();
        assert!(has_games(&w) && !w.games_button.is_visible());
        w.games.close.emit_clicked();
        settle();
        w.side.set_narrow(false);
        settle();
        assert!(has_games(&w) && !w.games_button.is_visible(), "there is room again");
        set_mode(&w, "explore");
        for is_narrow in [true, false] {
            w.side.set_narrow(is_narrow);
            settle();
            assert!(!w.side.is_open(), "nothing is selected");
            assert!(!w.games_button.is_visible());
        }
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_ready_game_starts_and_comes_back() {
        use crate::learn_ui::Choice::Ready as One;
        let s = Duration::from_secs;
        let w = open_learn("Ready");
        w.settings.set_string(settings::LIST, "un-members").unwrap();
        let list = || w.atlas.borrow().as_ref().unwrap().list;
        assert!(wait(|| list() == CountryList::UnMembers, s(20)));
        w.games.row(One(Ready::Flags)).emit_by_name::<()>("activated", &[]);
        w.games.row(One(Ready::World)).emit_by_name::<()>("activated", &[]);
        assert!(!w.games.root.is_sensitive(), "while it loads");
        assert!(wait(|| w.is_asking(), s(20)), "the game starts");
        let setup = Ready::Flags.setup();
        assert_eq!(w.round.borrow().as_ref().unwrap().setup, setup, "the first click counts");
        assert_eq!(settings::last_game(&w.learner().settings), Some(setup));
        assert!(!has_games(&w) && !w.games_button.is_visible());
        w.leave_game();
        assert_eq!(settings::mode(&w.settings), Mode::Learn);
        assert!(wait(|| list() == CountryList::UnMembers, s(20)));
        assert!(wait(|| has_games(&w), s(5)));
        assert!(w.games.root.is_sensitive());
        assert_eq!(w.games.entries(), Vec::<String>::new(), "it is always there");

        // One about an old map leads back to today's.
        let old = Setup { year: Some(1914), ..Ready::World.setup() };
        settings::set_played(&w.learner().settings, &[old]);
        w.show_layers();
        w.games.entry(0).emit_by_name::<()>("activated", &[]);
        assert!(wait(|| w.is_asking(), s(20)), "the game starts");
        assert!(is_shown(&w, 1914));
        w.leave_game();
        let is_today = || w.atlas.borrow().as_ref().is_some_and(|atlas| atlas.year().is_none());
        assert!(wait(is_today, s(20)));
        assert!(wait(|| has_games(&w), s(5)));
        assert_eq!(settings::mode(&w.settings), Mode::Learn);
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_game_is_offered_again_once() {
        let s = Duration::from_secs;
        let w = open_learn("Again");
        let flags = Setup { topics: vec![Topic::Flag], lives: Some(3), ..europe() };
        for setup in [flags.clone(), europe(), Ready::World.setup(), flags.clone()] {
            w.play_setup(setup.clone(), true);
            assert!(wait(|| w.is_asking(), s(20)), "the game starts");
            w.leave_game();
            assert!(wait(|| has_games(&w) && w.games.root.is_sensitive(), s(20)));
        }
        assert_eq!(w.games.entries(), ["Flag · Europe · 3 lives", "Location · Europe"]);
        w.games.entry(1).emit_by_name::<()>("activated", &[]);
        assert!(wait(|| w.is_asking(), s(20)), "the game starts");
        assert_eq!(w.round.borrow().as_ref().unwrap().setup, europe());
        let key = w.round.borrow().as_ref().unwrap().key.clone().unwrap();
        settings::record(&w.learner().settings, &key, Score { points: 7, millis: None });
        w.leave_game();
        assert_eq!(w.games.entries(), ["Location · Europe", "Flag · Europe · 3 lives"]);

        w.play(Choice::Edit(flags));
        let dialog = w.window.visible_dialog().unwrap();
        let rules: adw::ExpanderRow = titled(dialog.upcast_ref(), "Rules").unwrap();
        assert_eq!(rules.subtitle(), "3 lives", "it begins with that game");
        dialog.force_close();

        w.play(Choice::Remove(europe()));
        assert_eq!(w.games.entries(), ["Flag · Europe · 3 lives"]);
        assert!(w.games.entry(0).is_focus(), "the next one");
        assert_eq!(settings::best(&w.learner().settings, &key).points, 7, "the best score stays");
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn games_about_units_are_counted_in_learn() {
        let s = Duration::from_secs;
        let w = open_learn("Counted");
        let topics = vec![Topic::Subdivision];
        let country = Some("SVN".into());
        let slovenia = Setup { topics, country, lives: Some(3), ..Ready::World.setup() };
        settings::set_played(&w.learner().settings, std::slice::from_ref(&slovenia));
        w.show_layers();
        assert!(wait(|| w.games.position(&slovenia) == Some(0), s(30)), "counted and shown");

        // A later map has them too.
        let shown = || w.atlas.borrow().as_ref().unwrap().clone();
        let first = shown();
        w.settings.set_string(settings::LIST, "un-members").unwrap();
        assert!(wait(|| !Arc::ptr_eq(&first, &shown()), s(20)));
        assert!(!shown().catalogs.has_units() && w.catalogs(&shown()).has_units());
        assert_eq!(w.games.position(&slovenia), Some(0));
        w.play(Choice::Remove(slovenia.clone()));
        assert_eq!(w.games.position(&slovenia), None);
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn many_games_are_unfolded() {
        let w = open_learn("Many");
        let games: Vec<Setup> =
            (2..9).map(|lives| Setup { lives: Some(lives), ..europe() }).collect();
        settings::set_played(&w.learner().settings, &games);
        w.show_layers();
        assert_eq!(w.games.entries().len(), 5);
        assert_eq!(w.games.more().title(), "Show All (7)");
        assert!(w.games.more().is_visible());
        w.games.more().emit_by_name::<()>("activated", &[]);
        assert_eq!(w.games.entries().len(), 7);
        assert!(!w.games.more().is_visible());
        assert!(w.games.entry(5).is_focus(), "the first that was hidden");
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn mistakes_are_practised_from_learn() {
        use crate::learn_ui::Choice::Ready as One;
        let w = open_learn("Mistakes");
        let sea = {
            let atlas = w.atlas.borrow();
            let features = &atlas.as_ref().unwrap().world.features;
            let is_asked = |f: &&atlas_core::geography::Feature| {
                f.kind.group() == atlas_core::geography::Group::Seas && f.play.is_some()
            };
            features.iter().find(is_asked).unwrap().key.clone()
        };
        w.learner().notebook.note("find-places:FRA", false);
        w.learner().notebook.note(&format!("seas:{sea}"), false);
        w.show_layers();
        let row = w.games.row(One(Ready::Mistakes));
        assert_eq!(w.games.note(One(Ready::Mistakes)), "2 questions");
        row.emit_by_name::<()>("activated", &[]);
        assert!(wait(|| w.is_asking(), Duration::from_secs(20)), "the game starts");
        assert_eq!(w.round.borrow().as_ref().unwrap().game.total(), 2);
        assert_eq!(settings::last_game(&w.learner().settings), None);
        w.leave_game();
        assert!(row.is_visible());
        w.forget_practice();
        assert!(!row.is_visible());
        w.window.destroy();
    }

    /// The step of a place on the map, or nothing if the map shows no progress.
    fn level_of(w: &Window, key: &str) -> Option<Option<Level>> {
        let atlas = w.atlas.borrow().clone().unwrap();
        let i = atlas.world.places.iter().position(|p| p.key == key).unwrap();
        w.map.progress().as_ref().map(|levels| {
            assert_eq!(levels.len(), atlas.world.places.len());
            levels[i]
        })
    }

    fn know_france(w: &Window) {
        (0..10).for_each(|_| w.learner().notebook.note("find-places:FRA", true));
        w.learner().notebook.note("flag:FRA", false);
        w.show_layers();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn learn_shows_progress() {
        let w = open_learn("Progress");
        know_france(&w);
        w.settings.set_boolean("show-rivers", true).unwrap();
        assert_eq!(level_of(&w, "FRA"), Some(Some(Level::Asked(10))));
        assert_eq!(level_of(&w, "DEU"), Some(Some(Level::NotAsked)));
        let places = w.atlas.borrow().as_ref().unwrap().world.places.len();
        assert_eq!(w.progress.counts(), [places - 1, 0, 0, 1]);
        assert!(w.progress.root.is_mapped() && !w.legend.root.is_visible());
        let saved = Layers::read(&w.settings);
        assert!(saved.areas.conflicts && saved.geography[2]);
        assert_eq!(w.map.layers(), saved.learning());

        w.progress.choose(Topic::Flag);
        assert_eq!(level_of(&w, "FRA"), Some(Some(Level::Asked(0))));
        let asked = w.map.progress().as_ref().unwrap().iter().flatten().count();
        assert!(asked < places, "some have no flag of their own");
        assert_eq!(w.progress.counts(), [asked - 1, 1, 0, 0]);

        set_mode(&w, "explore");
        assert_eq!(*w.map.progress(), None);
        assert!(!w.progress.root.is_visible() && w.legend.root.is_visible());
        assert_eq!(w.map.layers(), saved);
        let river = w
            .atlas
            .borrow()
            .as_ref()
            .unwrap()
            .world
            .features
            .iter()
            .position(|f| f.kind.group() == atlas_core::geography::Group::Rivers);
        w.go_to(atlas_core::search::Found::Feature(FeatureId(river.unwrap() as u16)));
        assert!(w.map.spotlight().is_some());
        set_mode(&w, "learn");
        assert_eq!(w.map.spotlight(), None, "nothing but countries");
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn each_right_answer_changes_the_map() {
        let w = open_learn("Shades");
        for score in [4, 5] {
            while w.learner().notebook.progress().score("find-places:FRA") < score {
                w.learner().notebook.note("find-places:FRA", true);
            }
            w.show_layers();
            assert_eq!(level_of(&w, "FRA"), Some(Some(Level::Asked(score))));
            assert_eq!(w.progress.counts()[1..], [0, 1, 0], "still Learning");
        }
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn an_old_map_has_no_progress() {
        let w = open_learn("OldProgress");
        explore(&w, true);
        assert!(wait(|| is_shown(&w, 1914), Duration::from_secs(20)));
        assert_eq!(*w.map.progress(), None);
        set_mode(&w, "learn");
        assert!(is_shown(&w, 1914), "today's map is not there yet");
        assert_eq!(*w.map.progress(), None);
        assert!(!w.progress.root.is_visible());
        let is_right = || {
            let is_old = w.atlas.borrow().as_ref().unwrap().year().is_some();
            assert!(!is_old || w.map.progress().is_none());
            !is_old && w.map.progress().is_some()
        };
        assert!(wait(is_right, Duration::from_secs(20)));
        assert!(w.progress.root.is_visible());
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn progress_follows_the_map() {
        let w = open_learn("ProgressMap");
        know_france(&w);
        w.settings.set_string(settings::LIST, "un-members").unwrap();
        let list = || w.atlas.borrow().as_ref().unwrap().list;
        assert!(wait(|| list() == CountryList::UnMembers, Duration::from_secs(20)));
        assert_eq!(level_of(&w, "FRA"), Some(Some(Level::Asked(10))));
        w.settings.set_string(settings::PROJECTION, "mercator").unwrap();
        let projection = || w.atlas.borrow().as_ref().unwrap().projection;
        let mercator = atlas_core::project::Projection::from_id("mercator");
        assert!(wait(|| projection() == mercator, Duration::from_secs(20)));
        assert_eq!(level_of(&w, "FRA"), Some(Some(Level::Asked(10))));
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn progress_follows_the_player() {
        let w = open_learn("ProgressPlay");
        w.start_game(europe());
        assert!(wait(|| w.is_asking(), Duration::from_secs(20)), "the game starts");
        assert!(!w.progress.root.is_visible());
        let asked = w.round.borrow().as_ref().unwrap().game.question().unwrap().thing;
        let Thing::Place(id) = asked else { panic!("a country") };
        let key = w.atlas.borrow().as_ref().unwrap().world.places[id.index()].key.clone();
        let click = atlas_core::spatial::Click { on: Some(asked), ..Default::default() };
        let verdict = w.round.borrow_mut().as_mut().unwrap().game.judge(&click);
        w.follow(verdict);
        assert_eq!(*w.map.progress(), None, "not in a game");
        w.leave_game();
        assert_eq!(level_of(&w, &key), Some(Some(Level::Asked(1))));
        assert!(w.progress.root.is_visible());
        w.forget_practice();
        assert_eq!(level_of(&w, &key), Some(Some(Level::NotAsked)));
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_card_tells_the_step() {
        let w = open_learn("Card");
        know_france(&w);
        let place = |key: &str| {
            let atlas = w.atlas.borrow().clone().unwrap();
            atlas.world.places.iter().find(|p| p.key == key).unwrap().id
        };
        w.map.point_at(Hit::Place(place("FRA")));
        assert_eq!(w.card.text(), ("France".into(), "Known, 10 of 10".into(), false));
        w.progress.choose(Topic::Flag);
        assert!(!w.card.root.is_visible(), "it was about another topic");
        let bare = {
            let levels = w.map.progress();
            let i = levels.as_ref().unwrap().iter().position(|level| level.is_none()).unwrap();
            atlas_core::model::PlaceId(i as u16)
        };
        w.map.point_at(Hit::Place(bare));
        let (_, line, has_flag) = w.card.text();
        assert_eq!((line.as_str(), has_flag), ("No question", false));
        set_mode(&w, "explore");
        w.map.point_at(Hit::Place(place("FRA")));
        let (_, line, has_flag) = w.card.text();
        assert!(line.contains("Paris") && has_flag, "{line}");
        w.window.destroy();
    }

    /// Run with `SIZE=360x300`, too.
    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_panel_fits_a_narrow_window() {
        let w = open_learn("NarrowPanel");
        w.window.unfullscreen();
        w.window.set_default_size(360, 300);
        w.side.set_narrow(true);
        w.games.close.emit_clicked();
        let is_laid_out = || w.games_button.is_mapped() && w.games_button.width() > 0;
        assert!(wait(is_laid_out, Duration::from_secs(10)));
        wait(|| false, Duration::from_millis(500));
        let within = |inner: &gtk::Widget| inner.compute_bounds(&w.map).unwrap();
        let (panel, button) =
            (within(w.progress.root.upcast_ref()), within(w.games_button.upcast_ref()));
        let map = gtk::graphene::Rect::new(0.0, 0.0, w.map.width() as f32, w.map.height() as f32);
        assert!(map.contains_rect(&panel) && map.contains_rect(&button), "{panel:?} {button:?}");
        assert!(panel.width() <= 336.0 && panel.height() <= 130.0, "{panel:?}");
        assert!(panel.intersection(&button).is_none());
        fn labels(of: &gtk::Widget, found: &mut Vec<gtk::Label>) {
            found.extend(of.downcast_ref().cloned());
            let children = std::iter::successors(of.first_child(), |child| child.next_sibling());
            children.for_each(|child| labels(&child, found));
        }
        let mut found = vec![];
        labels(w.progress.root.upcast_ref(), &mut found);
        assert!(found.len() >= 7);
        for label in found {
            assert!(!label.layout().is_ellipsized(), "{} is cut off", label.label());
        }
        w.window.destroy();
    }

    /// Clicks on the map where the name of a country is.
    fn click_country(w: &Window, key: &str) {
        let atlas = w.atlas.borrow().clone().unwrap();
        let place = atlas.world.places.iter().find(|p| p.key == key).unwrap();
        w.map.click_on(w.map.camera().to_screen(place.shape.label_at, w.map.size()));
        wait(|| w.offer.root.is_mapped(), Duration::from_secs(2));
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_click_in_learn_offers_a_game() {
        let s = Duration::from_secs;
        let w = open_learn("Offer");
        click_country(&w, "MLT");
        assert!(w.offer.root.is_mapped(), "a dot can be clicked, too");
        assert_eq!(w.offer.text(), ["Malta", "Location: Not asked", "Play Europe"]);
        let malta = w.map.activated().unwrap();
        w.map.point_at(malta);
        assert!(!w.card.root.is_visible(), "it would say the same behind the popover");
        w.offer.root.popdown();
        wait(|| w.map.is_focus(), Duration::from_secs(2));
        assert!(w.map.is_focus(), "Enter must not start a game");
        w.map.point_at(malta);
        assert!(w.card.root.is_visible());
        click_country(&w, "RUS");
        let russia = ["Russia", "Location: Not asked", "Play Asia", "Play Europe"];
        assert_eq!(w.offer.text(), russia);
        click_country(&w, "FRA");
        assert!(w.offer.root.is_mapped());
        assert_eq!(w.offer.text(), ["France", "Location: Not asked", "Play Europe"]);
        assert!(w.map.selected().is_none() && has_games(&w));

        w.offer.play(0);
        assert!(wait(|| w.is_asking(), s(20)), "the game starts");
        assert_eq!(w.round.borrow().as_ref().unwrap().setup, europe());
        assert_eq!(settings::last_game(&w.learner().settings), Some(europe()));
        assert!(wait(|| !w.offer.root.is_mapped(), s(5)));
        w.leave_game();
        assert!(wait(|| has_games(&w), s(5)));

        w.progress.choose(Topic::Flag);
        click_country(&w, "FRA");
        assert_eq!(w.offer.text(), ["France", "Flag: Not asked", "Play Europe"]);
        w.offer.play(0);
        assert!(wait(|| w.is_asking(), s(20)), "the game starts");
        assert_eq!(w.round.borrow().as_ref().unwrap().setup.topics, [Topic::Flag]);
        w.leave_game();
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_click_beside_countries_offers_nothing() {
        let w = open_learn("NoOffer");
        w.map.click_on((2.0, 2.0));
        wait(|| false, Duration::from_millis(400));
        assert!(!w.offer.root.is_mapped() && has_games(&w));
        w.progress.choose(Topic::Capital);
        click_country(&w, "ATA");
        assert_eq!(w.offer.text(), ["Antarctica", "Capital: No question", "Play Antarctica"]);
        set_mode(&w, "explore");
        assert!(wait(|| !w.offer.root.is_mapped(), Duration::from_secs(5)));
        click_country(&w, "FRA");
        assert!(!w.offer.root.is_mapped() && w.pane.root.is_mapped());
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_offer_goes_with_its_map() {
        use crate::learn_ui::Choice::Ready as One;
        let s = Duration::from_secs;
        let w = open_learn("OfferGoes");
        let is_gone = || !w.offer.root.is_mapped();
        click_country(&w, "FRA");
        assert!(!is_gone());
        let before = w.loads.get();
        let shown = w.atlas.borrow().clone();
        glib::spawn_future_local(glib::clone!(
            #[strong]
            w,
            async move { w.load().await }
        ));
        let is_new = || !Arc::ptr_eq(shown.as_ref().unwrap(), w.atlas.borrow().as_ref().unwrap());
        assert!(wait(is_new, s(20)) && w.loads.get() > before);
        wait(|| false, Duration::from_millis(300));
        assert!(!is_gone(), "the same map was only read again, as when Learn opens");
        assert_eq!(level_of(&w, "FRA"), Some(Some(Level::NotAsked)));
        w.settings.set_string(settings::PROJECTION, "mercator").unwrap();
        assert!(wait(is_gone, s(20)), "another projection");
        click_country(&w, "FRA");
        assert!(!is_gone());
        w.settings.set_string(settings::LIST, "un-members").unwrap();
        assert!(wait(is_gone, s(20)), "other places");
        click_country(&w, "FRA");
        // This one has another list, so that it has to load.
        w.games.row(One(Ready::Flags)).emit_by_name::<()>("activated", &[]);
        assert!(!w.games.root.is_sensitive(), "it loads");
        w.offer.play(0);
        assert!(wait(|| w.is_asking(), s(20)), "the game starts");
        assert_eq!(w.round.borrow().as_ref().unwrap().setup, Ready::Flags.setup());
        assert_eq!(settings::last_game(&w.learner().settings), Some(Ready::Flags.setup()));
        assert!(wait(is_gone, s(5)));
        w.leave_game();
        w.window.destroy();
    }

    /// Opens History in a year and selects a state there.
    fn open_state(app: &str, year: i32, name: &str) -> Rc<Window> {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        let w = open(app);
        w.settings.set_int(settings::YEAR, year).unwrap();
        settings::set_history(&w.settings, true);
        w.window.present();
        assert!(wait(|| is_shown(&w, year), Duration::from_secs(20)), "the world loads");
        let atlas = w.atlas.borrow().clone().unwrap();
        let id = atlas.world.places.iter().position(|place| place.name == name).unwrap();
        w.select(Hit::Place(atlas_core::model::PlaceId(id as u16)));
        w
    }

    fn is_shown(w: &Window, year: i32) -> bool {
        w.atlas.borrow().as_ref().is_some_and(|atlas| atlas.year() == Some(year))
    }

    /// The name of the place that the open pane tells about.
    fn selected(w: &Window) -> Option<String> {
        let Hit::Place(id) = w.map.selected().filter(|_| w.side.is_open())? else {
            return None;
        };
        Some(w.atlas.borrow().as_ref()?.world.places[id.index()].name.clone())
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_state_stays_selected() {
        let w = open_state("Stays", 1880, "French Third Republic");
        for (year, name) in [
            (1914, Some("French Third Republic")),
            (1938, Some("French Third Republic")),
            (1989, None),
        ] {
            w.settings.set_int(settings::YEAR, year).unwrap();
            assert!(wait(|| is_shown(&w, year), Duration::from_secs(20)));
            assert_eq!(selected(&w).as_deref(), name, "in {year}");
            assert_eq!(w.side.is_open(), name.is_some(), "in {year}");
        }
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_timeline_keeps_the_keyboard() {
        let w = open_state("TimelineKeys", 1914, "French Third Republic");
        w.timeline.stop(1914).grab_focus();
        for (year, is_open) in [(1938, true), (1989, false)] {
            press(&w.timeline.stops, gdk::Key::Right);
            assert!(wait(|| is_shown(&w, year), Duration::from_secs(20)));
            wait(|| false, Duration::from_millis(500));
            assert_eq!(w.side.is_open(), is_open, "in {year}");
            assert!(w.timeline.stop(year).is_focus(), "in {year}");
        }
        // Closing the pane from inside leads back to the map.
        w.open(Hit::Place(atlas_core::model::PlaceId(0)));
        assert!(wait(|| w.pane.close.grab_focus(), Duration::from_secs(5)));
        assert!(w.pane.close.is_focus());
        w.pane.close.emit_clicked();
        assert!(wait(|| w.map.is_focus(), Duration::from_secs(5)), "back to the map");
        w.window.destroy();
    }

    /// A game about the units of one country.
    fn units_of(country: &str) -> Setup {
        Setup {
            topics: vec![Topic::Subdivision],
            country: Some(country.into()),
            ..Ready::World.setup()
        }
    }

    /// The same for the countries of a continent.
    fn units_in(continent: atlas_core::continents::Continent) -> Setup {
        Setup { country: None, continents: vec![continent], ..units_of("") }
    }

    fn shown_atlas(w: &Window) -> Arc<Atlas> {
        w.atlas.borrow().clone().unwrap()
    }

    /// The country of a unit of the map that is shown, by its number.
    fn home_of(w: &Window, unit: Thing) -> atlas_core::model::PlaceId {
        let Thing::Place(id) = unit else { panic!("only units are asked") };
        shown_atlas(w).world.parts.as_ref().unwrap().home[id.index()]
    }

    fn country_name(w: &Window, id: atlas_core::model::PlaceId) -> String {
        shown_atlas(w).world.parts.as_ref().unwrap().countries.places[id.index()].name.clone()
    }

    fn country_id(w: &Window, key: &str) -> atlas_core::model::PlaceId {
        let keys = &shown_atlas(w).countries.as_ref().unwrap().keys.clone();
        atlas_core::model::PlaceId(keys.iter().position(|k| k == key).unwrap() as u16)
    }

    fn asked(w: &Window) -> Thing {
        w.round.borrow().as_ref().unwrap().game.question().unwrap().thing
    }

    fn lives(w: &Window) -> Option<u32> {
        w.round.borrow().as_ref().unwrap().game.lives()
    }

    /// Shows the whole world, where most countries are closed.
    fn look_from_afar(w: &Window) {
        w.map.set_camera(Camera::fit(w.map.screen(), w.map.camera().projection));
    }

    /// Long enough for a flight, and for the next click not to be a double one.
    fn land() {
        wait(|| false, Duration::from_millis(900));
    }

    fn part_of(w: &Window, unit: Thing) -> [f32; 4] {
        main_box(&shown_atlas(w).world, unit)
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_country_is_played() {
        let w = open_learn("PlayCountry");
        // The same map serves for both, whatever else the second setup says.
        let stale = Setup { year: Some(1914), list: CountryList::UnMembers, ..units_of("UKR") };
        for (setup, key) in [
            (Setup { lives: None, ..units_of("UKR") }, "subdivision:UKR:lives-unlimited"),
            (stale, "subdivision:UKR"),
        ] {
            let loads = w.loads.get();
            start(&w, setup);
            let is_first = w.round.borrow().as_ref().unwrap().setup.year.is_none();
            assert_eq!(w.loads.get() - loads, u32::from(is_first));
            land();
            let atlas = shown_atlas(&w);
            assert_eq!((atlas.world.places.len(), atlas.year()), (27, None));
            let [left, bottom, right, top] = atlas.countries.as_ref().unwrap().frames[0];
            let covered = w.map.screen().covered;
            for corner in [[left, bottom], [right, top]] {
                let (x, y) = w.map.camera().to_screen(corner, w.map.size());
                assert!((0.0..=w.map.width() as f32).contains(&x), "{x}");
                assert!((covered.top..=w.map.height() as f32).contains(&y), "{y}");
            }
            let frame = [left, bottom, right, top];
            let closest = Camera::framing(frame, atlas.projection, w.map.screen()).scale;
            let scale = w.map.camera().scale;
            assert!((scale / closest - 1.0).abs() < 0.1, "{scale} instead of {closest}");
            let (_, texts) = shown_in(w.game_bar.card.upcast_ref());
            assert_eq!(texts, [format!("Find: {}", name(&atlas.world, asked(&w)))]);

            for _ in 0..27 {
                answer(&w);
            }
            assert!(!w.is_asking() && w.result.root.is_visible());
            assert_eq!(w.round.borrow().as_ref().unwrap().key.as_deref(), Some(key));
            assert_eq!(settings::best(&w.learner().settings, key).points, 27);
        }
        assert_eq!(w.learner().notebook.progress().score("subdivision:UA-43"), 2);
        w.leave_game();
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_closed_country_is_flown_to() {
        let w = open_learn("ClosedCountry");
        let europe = units_in(atlas_core::continents::Continent::Europe);
        let slovenia = || {
            let id = country_id(&w, "SVN");
            let at = shown_atlas(&w).with_coasts().0[id.index()].shape.label_at;
            w.map.camera().to_screen(at, w.map.size())
        };
        let click = || w.map.click_on(slovenia());
        let has_pointer = || {
            w.map.hover_at(slovenia());
            w.map.cursor().and_then(|cursor| cursor.name()).as_deref() == Some("pointer")
        };
        let is_open = || w.map.is_country_open(country_id(&w, "SVN"));
        let elapsed =
            || w.round.borrow().as_ref().unwrap().clock.elapsed(moment()) > Duration::ZERO;
        for (width, height) in [(1280, 720), (360, 300)] {
            resize(&w, width, height);
            start(&w, europe.clone());
            land();
            assert!(!is_open());
            assert!(has_pointer());
            click();
            assert!(w.is_asking() && lives(&w) == Some(1), "it is no mistake");
            let time = || w.round.borrow().as_ref().unwrap().clock.elapsed(moment());
            let before = time();
            land();
            assert!(is_open(), "at {width} × {height}");
            assert!(time() > before + Duration::from_millis(800), "the clock goes on");

            // Neither does it fly while a mistake is shown, nor after the game.
            for lives in [None, Some(1)] {
                start(&w, Setup { lives, ..europe.clone() });
                while home_of(&w, asked(&w)) == country_id(&w, "SVN") {
                    w.start_game(Setup { lives, ..europe.clone() });
                }
                let verdict = w.round.borrow_mut().as_mut().unwrap().game.run_out();
                w.follow(verdict);
                land();
                look_from_afar(&w);
                let camera = w.map.camera();
                assert!(!has_pointer(), "with {lives:?}");
                click();
                assert!(elapsed());
                let round = w.round.borrow();
                assert!(!round.as_ref().unwrap().game.is_paused(), "a click goes on");
                assert_eq!(round.as_ref().unwrap().game.question().is_some(), lives.is_none());
                drop(round);
                land();
                assert_eq!(w.map.camera(), camera, "with {lives:?}");
            }
        }
        w.leave_game();
        w.window.destroy();
    }

    /// Clicks a unit of another country that has a capital.
    fn miss_abroad(w: &Rc<Window>) -> (Thing, Thing) {
        let world = &shown_atlas(w).world;
        let asked = asked(w);
        let is_wrong = |thing: &Thing| {
            w.map.mark(*thing) == Mark::Open && home_of(w, *thing) != home_of(w, asked)
        };
        let known = world.places.iter().filter(|p| p.capital().is_some());
        let clicked = known.map(|p| Thing::Place(p.id)).find(is_wrong).unwrap();
        let click = atlas_core::spatial::Click { on: Some(clicked), reach: vec![clicked] };
        let verdict = w.round.borrow_mut().as_mut().unwrap().game.judge(&click);
        w.follow(verdict);
        (clicked, asked)
    }

    /// What is said of a mistake and of its answer, which are in different countries.
    fn explained(w: &Window, clicked: Thing, asked: Thing) -> Vec<String> {
        let world = &shown_atlas(w).world;
        let says = |thing: Thing, before: &str, after: &str| {
            let Thing::Place(id) = thing else { panic!("only units are asked") };
            let (unit, country) = (&world.places[id.index()], country_name(w, home_of(w, thing)));
            let capital = unit.capital().map(|city| format!("Capital: {city}"));
            std::iter::once(format!("{before}{}, {country}{after}", unit.name)).chain(capital)
        };
        says(clicked, "That was ", "").chain(says(asked, "", " is marked on the map")).collect()
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_mistake_names_both_units() {
        let w = open_learn("UnitLesson");
        // Some of its countries have units far away.
        let oceania = units_in(atlas_core::continents::Continent::Oceania);
        for (width, height) in [(1280, 720), (360, 300)] {
            resize(&w, width, height);
            start(&w, Setup { lives: None, ..oceania.clone() });
            for _ in 0..12 {
                look_from_afar(&w);
                let (clicked, asked) = miss_abroad(&w);
                let (pictures, texts) = shown_in(w.game_bar.card.upcast_ref());
                assert_eq!((pictures, &texts), (0, &explained(&w, clicked, asked)));
                land();
                assert!(w.is_in_sight(part_of(&w, asked)), "{width}: {texts:?}");
                // It is not brought there again.
                let camera = w.map.camera();
                w.bring_into_view(asked);
                wait(|| false, Duration::from_millis(100));
                assert_eq!(w.map.camera(), camera);
                w.go_on();
                let home = home_of(&w, asked);
                assert!(w.map.is_country_open(home), "{} at {width}", country_name(&w, home));
            }

            // In one country that says nothing.
            let question = asked(&w);
            let is_near = |thing: &Thing| {
                *thing != question
                    && w.map.mark(*thing) == Mark::Open
                    && home_of(&w, *thing) == home_of(&w, question)
            };
            let world = &shown_atlas(&w).world;
            let near = world.places.iter().map(|p| Thing::Place(p.id)).find(is_near).unwrap();
            let click = atlas_core::spatial::Click { on: Some(near), reach: vec![near] };
            let verdict = w.round.borrow_mut().as_mut().unwrap().game.judge(&click);
            w.follow(verdict);
            let (_, texts) = shown_in(w.game_bar.card.upcast_ref());
            let marked = format!("{} is marked on the map", name(world, question));
            let was = format!("That was {}", name(world, near));
            assert!(texts.contains(&was) && texts.contains(&marked), "{texts:?}");
            w.go_on();
            // It does if nothing was clicked.
            let question = asked(&w);
            let verdict = w.round.borrow_mut().as_mut().unwrap().game.run_out();
            w.follow(verdict);
            let (_, texts) = shown_in(w.game_bar.card.upcast_ref());
            let country = country_name(&w, home_of(&w, question));
            let marked = format!("{}, {country} is marked on the map", name(world, question));
            assert!(texts.iter().any(|text| text.ends_with(&marked)), "{texts:?}");

            start(&w, Setup { lives: Some(1), ..oceania.clone() });
            let (clicked, asked) = miss_abroad(&w);
            let (pictures, texts) = shown_in(w.result.root.upcast_ref());
            assert_eq!(pictures, 0);
            let expected = explained(&w, clicked, asked);
            assert!(expected.iter().all(|text| texts.contains(text)), "{expected:?} in {texts:?}");
            land();
            assert!(w.map.is_in_view(part_of(&w, asked)));
        }
        w.leave_game();
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_right_unit_is_followed_by_a_reminder() {
        let w = open_learn("UnitReminder");
        let africa = units_in(atlas_core::continents::Continent::Africa);
        // The regions of Slovenia have no capital.
        let start = |setup: Setup| {
            w.start_game(setup.clone());
            let is_on = || w.is_asking() && w.round.borrow().as_ref().unwrap().setup == setup;
            assert!(wait(is_on, Duration::from_secs(20)), "the game starts");
        };
        for setup in [units_of("UKR"), units_of("SVN"), africa] {
            start(setup);
            let found = answer(&w);
            let Thing::Place(id) = found else { panic!("only units are asked") };
            let unit = shown_atlas(&w).world.places[id.index()].clone();
            let mut expected = vec![unit.name.clone(), country_name(&w, home_of(&w, found))];
            expected.extend(unit.capital().map(|city| format!("Capital: {city}")));
            assert!(w.reminder.root.is_visible());
            assert_eq!(shown_in(w.reminder.root.upcast_ref()), (0, expected));
            assert_eq!(w.map.mark(found), Mark::Right);
        }
        // Countries have no line for a country.
        start(Ready::World.setup());
        assert!(shown_atlas(&w).countries.is_none(), "another map for another game");
        let found = answer(&w);
        assert!(reminds_of(&w, found));
        w.leave_game();
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_country_is_below_the_question() {
        let w = open_learn("UnitQuestion");
        start(&w, units_in(atlas_core::continents::Continent::Africa));
        for _ in 0..3 {
            let unit = asked(&w);
            let country = country_name(&w, home_of(&w, unit));
            let expected = [format!("Find: {}", name(&shown_atlas(&w).world, unit)), country];
            assert_eq!(shown_in(w.game_bar.card.upcast_ref()).1, expected);
            answer(&w);
        }
        w.leave_game();
        w.window.destroy();
    }

    fn has_countries(w: &Window) -> bool {
        shown_atlas(w).countries.is_none()
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_map_before_comes_back() {
        let w = open_state("MapBefore", 1914, "French Third Republic");
        let leave = |name: &str| {
            wait(|| false, Duration::from_millis(600));
            let mut camera = w.map.camera();
            camera.zoom_at((500.0, 300.0), 5.0, w.map.screen());
            w.map.set_camera(camera);
            let (year, camera) = (shown_atlas(&w).year(), w.map.camera());
            start(&w, units_of("SVN"));
            assert_eq!(shown_atlas(&w).world.places.len(), 12);
            land();
            w.leave_game();
            assert!(wait(|| has_countries(&w) && w.side.is_open(), Duration::from_secs(20)));
            wait(|| false, Duration::from_millis(600));
            assert_eq!(shown_atlas(&w).year(), year);
            assert_eq!(selected(&w).as_deref(), Some(name));
            assert_eq!(w.map.camera(), camera);
        };
        leave("French Third Republic");
        // With the list that a map of units has.
        w.settings.set_string(settings::LIST, CountryList::Everything.id()).unwrap();
        settings::set_history(&w.settings, false);
        assert!(wait(|| shown_atlas(&w).year().is_none(), Duration::from_secs(20)));
        let atlas = shown_atlas(&w);
        assert_eq!(atlas.list, CountryList::Everything);
        let france = atlas.world.places.iter().find(|place| place.key == "FRA").unwrap().id;
        w.select(Hit::Place(france));
        leave("France");
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn units_are_no_countries_in_explore() {
        let w = open_state("UnitsInExplore", 1914, "French Third Republic");
        start(&w, units_of("SVN"));
        land();
        let unit = shown_atlas(&w).world.places[0].shape.label_at;
        w.leave_game();
        // Until the map from before is there.
        assert!(!has_countries(&w) && !w.is_learning());
        let at = w.map.camera().to_screen(unit, w.map.size());
        w.map.hover_at(at);
        assert!(w.map.hovered().is_none() && w.map.cursor().is_none());
        w.map.click_on(at);
        assert!(w.map.selected().is_none() && !w.side.is_open());
        assert!(wait(|| has_countries(&w) && w.side.is_open(), Duration::from_secs(20)));
        assert_eq!(selected(&w).as_deref(), Some("French Third Republic"));
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn units_are_no_countries_in_learn() {
        let w = open_learn("UnitsInLearn");
        let is_learning = || w.progress.root.is_visible() && w.map.progress().is_some();
        assert!(is_learning());
        start(&w, units_of("SVN"));
        assert!(!is_learning());
        w.leave_game();
        // Until the map from before is there.
        assert!(!has_countries(&w) && w.is_learning());
        assert!(w.map.progress().is_none() && !w.progress.root.is_visible());
        w.offer_games(atlas_core::model::PlaceId(0));
        assert!(!w.offer.root.is_visible());
        assert!(wait(|| has_countries(&w), Duration::from_secs(20)) && is_learning());
        w.window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn a_game_about_an_unknown_country_does_not_start() {
        let w = open_learn("UnknownCountry");
        let before = shown_atlas(&w);
        w.start_game(units_of("XXX"));
        assert!(!w.games.root.is_sensitive());
        assert!(wait(|| w.games.root.is_sensitive(), Duration::from_secs(20)));
        assert!(!w.is_playing() && Arc::ptr_eq(&before, &shown_atlas(&w)));
        let text = "The game could not be started";
        let is_told = || shown_in(w.toasts.upcast_ref()).1.iter().any(|shown| shown == text);
        assert!(wait(is_told, Duration::from_secs(5)));
        w.window.destroy();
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
