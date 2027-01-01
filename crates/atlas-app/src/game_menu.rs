//! The menu that sets up a game.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use atlas_core::continents::Continent;
use atlas_core::geography::Group;
use atlas_core::history::YEARS_WITH_CONTINENTS;
use atlas_core::lists::CountryList;
use atlas_core::progress::Progress;
use atlas_core::setup::{Catalog, Pick, Setup, Topic};
use atlas_core::timing::Score;
use gtk::{gio, glib};

use crate::choice::{self, Choice};
use crate::game_ui::score_text;
use crate::i18n::{tr, trf};
use crate::layers_ui::{list_name, map_choices};
use crate::settings::{self, MAX_LIVES, MAX_SECONDS};
use crate::store::Catalogs;

pub fn continent_name(continent: Continent) -> String {
    match continent {
        Continent::Africa => tr("Africa"),
        Continent::Antarctica => tr("Antarctica"),
        Continent::Asia => tr("Asia"),
        Continent::Europe => tr("Europe"),
        Continent::NorthAmerica => tr("North America"),
        Continent::Oceania => tr("Oceania"),
        Continent::SouthAmerica => tr("South America"),
    }
}

pub fn topic_name(topic: Topic) -> String {
    match topic {
        // Translators: a game about where countries are.
        Topic::Location => tr("Location"),
        Topic::Flag => tr("Flag"),
        Topic::Capital => tr("Capital"),
        Topic::Nature(group) => group_name(group),
        // Translators: a game about the parts of countries, such as states and provinces.
        Topic::Subdivision => tr("Subdivisions"),
    }
}

fn group_name(group: Group) -> String {
    match group {
        Group::Seas => tr("Seas"),
        Group::Bays => tr("Bays"),
        Group::Straits => tr("Straits"),
        Group::Lakes => tr("Lakes"),
        Group::Rivers => tr("Rivers"),
        Group::Peaks => tr("Peaks"),
        // Translators: mountain ranges.
        Group::Ranges => tr("Ranges"),
        Group::Deserts => tr("Deserts"),
        Group::FamousPlaces => tr("Famous Places"),
    }
}

pub fn pick_name(pick: Pick) -> String {
    match pick {
        // Translators: a game that asks questions in any order.
        Pick::Random => tr("Random"),
        // Translators: a game in which places that the player does not know well tend to come first.
        Pick::WeakFirst => tr("Weak Spots First"),
        // Translators: a game that only asks what the player got wrong before.
        Pick::Mistakes => tr("My Mistakes"),
    }
}

/// Explains what the name does not say.
fn pick_text(pick: Pick) -> String {
    match pick {
        Pick::Random => String::new(),
        Pick::WeakFirst => tr("What you know less tends to come sooner"),
        Pick::Mistakes => tr("Until you get each one right three times in a row"),
    }
}

/// The rules that differ from those of most games, such as "3 lives · 10 seconds".
pub fn rules(setup: &Setup) -> Option<String> {
    let count = |number: u32| number.to_string();
    let questions = setup.limit.map(|limit| match limit {
        1 => tr("1 question"),
        _ => trf("{} questions", &[&count(limit)]),
    });
    let lives = setup.has_lives().then(|| match setup.lives {
        Some(lives) => trf("{} lives", &[&count(lives)]),
        // Translators: a rule of a game, in which no number of mistakes ends it.
        None => tr("Unlimited lives"),
    });
    let seconds = setup.seconds.map(|seconds| match seconds {
        // Translators: how long each question of a game may take.
        1 => tr("1 second"),
        _ => trf("{} seconds", &[&count(seconds)]),
    });
    // The choice of questions says so for those that were missed before.
    let is_told = setup.repeat && setup.pick != Pick::Mistakes;
    // Translators: a rule of a game, in which missed questions come back until each is answered.
    let repeated = is_told.then(|| tr("Mistakes are repeated"));
    // Translators: a rule of a game, in which places do not turn gray once they are guessed.
    let coloured = (!setup.gray_out).then(|| tr("Places stay coloured"));
    let parts = [questions, lives, seconds, repeated, coloured];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// The numbers of questions to choose from, between "All" and "Custom".
const LIMITS: [u32; 4] = [10, 20, 50, 100];
/// As good as any larger number of questions, as there can never be so many.
const MAX_QUESTIONS: u32 = 99_999;
/// The times per question to choose from, between "No Limit" and "Custom".
const SECONDS: [u32; 5] = [5, 10, 20, 30, 60];
/// The numbers of lives to choose from, before "Unlimited" and "Custom".
const LIVES: [u32; 4] = [1, 3, 5, 10];
const UNLIMITED_ROW: u32 = LIVES.len() as u32;
const CUSTOM_LIVES_ROW: u32 = UNLIMITED_ROW + 1;

/// Of the dialog, in pixels.
const WIDTH: i32 = 460;

/// The row for a number that is typed, after those for no number and for each choice.
const fn custom_row(choices: &[u32]) -> u32 {
    choices.len() as u32 + 1
}

/// The row for a number or for none.
fn choice_row(choices: &[u32], number: Option<u32>) -> u32 {
    let Some(number) = number else { return 0 };
    choices.iter().position(|c| *c == number).map_or(custom_row(choices), |i| i as u32 + 1)
}

/// What a row means, which can be no number. Nothing if one has to be typed and makes no sense.
fn chosen(choices: &[u32], row: u32, typed: &str, max: u32) -> Option<Option<u32>> {
    match row {
        0 => Some(None),
        row if row == custom_row(choices) => parse_number(typed, max).map(Some),
        row => Some(choices.get(row as usize - 1).copied()),
    }
}

/// The row for a number of lives, or for unlimited ones.
fn lives_row(lives: Option<u32>) -> u32 {
    let Some(lives) = lives else { return UNLIMITED_ROW };
    LIVES.iter().position(|l| *l == lives).map_or(CUSTOM_LIVES_ROW, |i| i as u32)
}

/// What a row means, which can be unlimited lives. Nothing if a number has to be typed and makes no sense.
fn chosen_lives(row: u32, typed: &str) -> Option<Option<u32>> {
    match row {
        UNLIMITED_ROW => Some(None),
        CUSTOM_LIVES_ROW => parse_number(typed, MAX_LIVES).map(Some),
        row => LIVES.get(row as usize).map(|lives| Some(*lives)),
    }
}

/// A number above zero as it is typed. Larger ones than `max` become that.
fn parse_number(text: &str, max: u32) -> Option<u32> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Only numbers that are too large fail here.
    let number = text.parse().unwrap_or(u32::MAX).min(max);
    (number > 0).then_some(number)
}

/// The choices that matter, which are the ones to show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Parts {
    /// What counts as a country.
    list: bool,
    nature: bool,
    /// Famous natural places or all.
    which_ones: bool,
    continents: bool,
    /// What there is to ask about countries besides where they are.
    flag: bool,
    capital: bool,
}

/// `ticked` may have topics that are hidden. `on_map` are those that the map has questions about.
fn visible(year: Option<i32>, ticked: &[Topic], on_map: &[Topic]) -> Parts {
    let Some(year) = year else {
        return Parts {
            list: ticked.iter().any(|t| t.group().is_none()),
            nature: true,
            which_ones: ticked.iter().any(|t| t.group().is_some()),
            continents: true,
            flag: true,
            capital: true,
        };
    };
    Parts {
        continents: YEARS_WITH_CONTINENTS.contains(&year),
        flag: on_map.contains(&Topic::Flag),
        capital: on_map.contains(&Topic::Capital),
        ..Parts::default()
    }
}

/// How many questions the game will have or what is missing, and whether it can start. Instead of a setup
/// there can be a text that says what is missing for one.
fn summary(
    catalog: &Catalog,
    setup: Result<&Setup, String>,
    progress: &Progress,
    best: Score,
) -> (String, bool) {
    let missing = |text: String| (text, false);
    let setup = match setup {
        Ok(setup) => setup,
        Err(text) => return missing(text),
    };
    if catalog.effective(setup).topics.is_empty() {
        return missing(tr("Choose what to guess"));
    }
    if setup.has_continents() && setup.continents.is_empty() {
        return missing(tr("Choose where to play"));
    }
    let available = catalog.asked(setup, progress).len();
    let total = setup.limited(available);
    let mut text = match (total, available) {
        (0, _) if catalog.available(setup) > 0 => {
            return missing(tr("No mistakes to practise here"));
        }
        (0, _) => return missing(tr("There is nothing to ask here")),
        (1, 1) => tr("1 question"),
        _ if total == available => trf("{} questions", &[&total.to_string()]),
        // Translators: such as "50 of 170 questions", if the player wants fewer than there are.
        _ => trf("{} of {} questions", &[&total.to_string(), &available.to_string()]),
    };
    if best.points > 0 && setup.has_score() {
        text = format!("{text} · {}", trf("Best: {}", &[&score_text(best)]));
    }
    (text, true)
}

fn choice(label: String, active: bool) -> gtk::ToggleButton {
    let label = gtk::Label::builder().label(label).margin_start(8).margin_end(8).build();
    gtk::ToggleButton::builder().child(&label).active(active).css_classes(["choice"]).build()
}

fn choices<'a>(buttons: impl IntoIterator<Item = &'a gtk::ToggleButton>) -> adw::WrapBox {
    let all = adw::WrapBox::builder().child_spacing(6).line_spacing(6).build();
    buttons.into_iter().for_each(|button| all.append(button));
    all
}

fn rows(rows: &[&gtk::Widget]) -> gtk::ListBox {
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    rows.iter().for_each(|row| list.append(*row));
    list
}

fn heading(title: String) -> gtk::Label {
    gtk::Label::builder().label(title).xalign(0.0).css_classes(["heading"]).build()
}

fn section(heading: &gtk::Label, parts: &[&gtk::Widget]) -> gtk::Box {
    let section = gtk::Box::new(gtk::Orientation::Vertical, 10);
    section.append(heading);
    parts.iter().for_each(|part| section.append(*part));
    section
}

/// Those that are ticked.
fn on<T: Copy>(choices: &[(T, gtk::ToggleButton)]) -> Vec<T> {
    choices.iter().filter(|(_, button)| button.is_active()).map(|(t, _)| *t).collect()
}

/// The widgets that hold the choices. Those that are hidden keep theirs.
struct Form {
    /// The first row is today, then come the years.
    map: adw::ComboRow,
    years: Vec<i32>,
    /// Says "Countries" or "States".
    countries: gtk::Label,
    /// Whether the player ticked "Location", while a map that has nothing else to ask keeps it ticked.
    own_location: Cell<Option<bool>>,
    nature_section: gtk::Box,
    places_section: gtk::Box,
    topics: [(Topic, gtk::ToggleButton); 3],
    nature: [(Topic, gtk::ToggleButton); 9],
    /// The first row is only the famous ones.
    which: adw::ComboRow,
    which_frame: gtk::ListBox,
    list: adw::ComboRow,
    list_frame: gtk::ListBox,
    world: gtk::ToggleButton,
    continents: [(Continent, gtk::ToggleButton); 7],
    pick: adw::ComboRow,
    /// Holds the rules, which are those of most games unless its subtitle says otherwise.
    rules: adw::ExpanderRow,
    limit: adw::ComboRow,
    number: adw::EntryRow,
    time: adw::ComboRow,
    seconds: adw::EntryRow,
    lives: adw::ComboRow,
    life_count: adw::EntryRow,
    repeat: adw::SwitchRow,
    gray_out: adw::SwitchRow,
}

impl Form {
    /// `years` have a map.
    fn new(last: &Setup, years: Vec<i32>) -> Self {
        let noted = |title: String, choices: Vec<Choice>, selected: u32| {
            let row = choice::combo(title, choices);
            row.set_selected(selected);
            row
        };
        let combo = |title: String, names: Vec<String>, selected: u32| {
            noted(title, names.into_iter().map(Choice::from).collect(), selected)
        };
        let list = combo(
            // Translators: which list of countries a game uses.
            tr("Count as Countries"),
            CountryList::ALL.map(list_name).to_vec(),
            CountryList::ALL.iter().position(|l| *l == last.list).unwrap_or(0) as u32,
        );
        // Translators: whether a game asks about all lakes and so on, or only about the famous ones.
        let which = tr("Which Ones");
        // Translators: such as only the famous lakes.
        let which = combo(which, vec![tr("Famous"), tr("All")], u32::from(!last.famous));
        let mut limits = vec![tr("All")];
        limits.extend(LIMITS.map(|n| n.to_string()));
        // Translators: a number of questions that the player types.
        limits.push(tr("Custom"));
        // Translators: there is no limit for the time.
        let mut times = vec![tr("No Limit")];
        times.extend(SECONDS.map(|n| trf("{} seconds", &[&n.to_string()])));
        times.push(tr("Custom"));
        let entry = |title: String, number: u32| {
            adw::EntryRow::builder()
                .title(title)
                .input_purpose(gtk::InputPurpose::Digits)
                .text(number.to_string())
                .activates_default(true)
                .build()
        };
        let mut lives = LIVES.map(|n| n.to_string()).to_vec();
        // Translators: a number of lives that never runs out.
        lives.extend([tr("Unlimited"), tr("Custom")]);
        // Translators: how many mistakes a player can make in a game.
        let lives = combo(tr("Lives"), lives, lives_row(last.lives));
        lives.set_subtitle(&tr("How many mistakes end the game"));
        let own_lives = last.lives.filter(|lives| !LIVES.contains(lives));
        let topic = |t: Topic| (t, choice(topic_name(t), last.topics.contains(&t)));
        let topics = Topic::COUNTRIES.map(topic);
        let nature = Group::ALL.map(|group| topic(Topic::Nature(group)));
        let which_frame = rows(&[which.upcast_ref()]);
        // Translators: heading for the choice of seas, rivers, mountains and so on.
        let nature_section = section(
            &heading(tr("Nature")),
            &[choices(nature.iter().map(|(_, b)| b)).upcast_ref(), which_frame.upcast_ref()],
        );
        // Translators: all continents.
        let world = choice(tr("World"), Continent::ALL.iter().all(|c| last.continents.contains(c)));
        let continents =
            Continent::ALL.map(|c| (c, choice(continent_name(c), last.continents.contains(&c))));
        let places = choices(std::iter::once(&world).chain(continents.iter().map(|(_, b)| b)));
        // Translators: heading for the choice of continents.
        let places_section = section(&heading(tr("Where")), &[places.upcast_ref()]);
        let row = years.iter().position(|y| Some(*y) == last.year).map_or(0, |i| i + 1);
        Self {
            map: noted(tr("Map"), map_choices(&years), row as u32),
            years,
            countries: heading(tr("Countries")),
            own_location: Cell::new(None),
            nature_section,
            places_section,
            topics,
            nature,
            which_frame,
            which,
            list_frame: rows(&[list.upcast_ref()]),
            list,
            world,
            continents,
            // Translators: heading for the number of questions, the time, the lives and so on of a game.
            rules: adw::ExpanderRow::builder().title(tr("Rules")).build(),
            pick: combo(
                // Translators: whether a game asks at random or, for example, only about mistakes.
                tr("Which Questions"),
                Pick::ALL.map(pick_name).to_vec(),
                Pick::ALL.iter().position(|p| *p == last.pick).unwrap_or(0) as u32,
            ),
            limit: combo(tr("Number of Questions"), limits, choice_row(&LIMITS, last.limit)),
            // Translators: a number of questions that is not among those to choose from.
            number: entry(tr("Custom Number"), last.limit.unwrap_or(25)),
            time: combo(tr("Time per Question"), times, choice_row(&SECONDS, last.seconds)),
            seconds: entry(tr("Seconds per Question"), last.seconds.unwrap_or(15)),
            lives,
            // Translators: a number of lives that is not among those to choose from.
            life_count: entry(tr("Number of Lives"), own_lives.unwrap_or(2)),
            repeat: adw::SwitchRow::builder()
                .title(tr("Repeat Mistakes"))
                .subtitle(tr("Missed questions come back until each is right"))
                .active(last.repeat)
                .build(),
            gray_out: adw::SwitchRow::builder()
                .title(tr("Gray Out Guessed Places"))
                .subtitle(tr("Without it, clicking one again is a mistake"))
                .active(last.gray_out)
                .build(),
        }
    }

    fn page(&self) -> gtk::Box {
        let page = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .margin_top(6)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        let folded: [&gtk::Widget; 8] = [
            self.limit.upcast_ref(),
            self.number.upcast_ref(),
            self.time.upcast_ref(),
            self.seconds.upcast_ref(),
            self.lives.upcast_ref(),
            self.life_count.upcast_ref(),
            self.repeat.upcast_ref(),
            self.gray_out.upcast_ref(),
        ];
        folded.into_iter().for_each(|row| self.rules.add_row(row));
        let game = rows(&[self.pick.upcast_ref(), self.rules.upcast_ref()]);
        if !self.years.is_empty() {
            page.append(&rows(&[self.map.upcast_ref()]));
        }
        let topics = choices(self.topics.iter().map(|(_, b)| b));
        page.append(&section(
            &self.countries,
            &[topics.upcast_ref(), self.list_frame.upcast_ref()],
        ));
        page.append(&self.nature_section);
        page.append(&self.places_section);
        // Translators: heading for which questions a game asks, and its rules.
        page.append(&section(&heading(tr("Game")), &[game.upcast_ref()]));
        page
    }

    /// The year of the chosen map, or nothing for today's.
    fn year(&self) -> Option<i32> {
        self.years.get((self.map.selected() as usize).checked_sub(1)?).copied()
    }

    fn pick(&self) -> Pick {
        Pick::ALL.get(self.pick.selected() as usize).copied().unwrap_or_default()
    }

    /// Whether missed questions come back, so that lives mean nothing.
    fn repeats(&self) -> bool {
        self.repeat.is_active() || self.pick() == Pick::Mistakes
    }

    /// What the player ticked, also if that is hidden.
    fn ticked(&self) -> Vec<Topic> {
        let mut ticked = [on(&self.topics), on(&self.nature)].concat();
        if self.own_location.get() == Some(false) {
            ticked.retain(|topic| *topic != Topic::Location);
        }
        ticked
    }

    /// Keeps "Location" ticked while there is nothing else to ask.
    fn fix_location(&self, is_alone: bool) {
        for (_, button) in self.topics.iter().filter(|(topic, _)| *topic == Topic::Location) {
            button.set_sensitive(!is_alone);
            // The button reports its change, which leads here again, so remember first.
            match self.own_location.get() {
                None if is_alone => {
                    self.own_location.set(Some(button.is_active()));
                    button.set_active(true);
                }
                Some(own) if !is_alone => {
                    self.own_location.set(None);
                    button.set_active(own);
                }
                _ => {}
            }
        }
    }

    /// What is chosen, or what is missing.
    fn setup(&self) -> Result<Setup, String> {
        let (row, typed) = (self.limit.selected(), self.number.text());
        let limit = chosen(&LIMITS, row, &typed, MAX_QUESTIONS)
            .ok_or_else(|| tr("Enter a number of questions"))?;
        let (row, typed) = (self.time.selected(), self.seconds.text());
        let seconds = chosen(&SECONDS, row, &typed, MAX_SECONDS)
            .ok_or_else(|| tr("Enter a number of seconds"))?;
        let lives = chosen_lives(self.lives.selected(), &self.life_count.text())
            // It is hidden, so nobody could correct it.
            .or(self.repeats().then_some(Some(1)))
            .ok_or_else(|| tr("Enter a number of lives"))?;
        Ok(Setup {
            topics: self.ticked(),
            list: CountryList::ALL.get(self.list.selected() as usize).copied().unwrap_or_default(),
            continents: on(&self.continents),
            country: None,
            limit,
            gray_out: self.gray_out.is_active(),
            famous: self.which.selected() == 0,
            year: self.year(),
            seconds,
            lives,
            repeat: self.repeat.is_active(),
            pick: self.pick(),
        })
    }

    /// Shows only the choices that matter. `on_map` are the topics that the chosen map has.
    fn tidy(&self, on_map: &[Topic]) {
        let parts = visible(self.year(), &self.ticked(), on_map);
        self.fix_location(self.year().is_some() && !parts.flag && !parts.capital);
        // Translators: heading for the choice of what to ask about the states of an earlier year.
        let states = tr("States");
        let is_old = self.year().is_some();
        self.countries.set_label(&if is_old { states } else { tr("Countries") });
        for (topic, button) in &self.topics {
            button.set_visible(match topic {
                Topic::Flag => parts.flag,
                Topic::Capital => parts.capital,
                _ => true,
            });
        }
        self.list_frame.set_visible(parts.list);
        self.nature_section.set_visible(parts.nature);
        self.which_frame.set_visible(parts.which_ones);
        self.places_section.set_visible(parts.continents);
        self.pick.set_subtitle(&pick_text(self.pick()));
        self.lives.set_visible(!self.repeats());
        let has_own_lives = self.lives.selected() == CUSTOM_LIVES_ROW;
        self.life_count.set_visible(has_own_lives && !self.repeats());
        self.repeat.set_visible(self.pick() != Pick::Mistakes);
        self.number.set_visible(self.limit.selected() == custom_row(&LIMITS));
        self.seconds.set_visible(self.time.selected() == custom_row(&SECONDS));
        match self.setup() {
            // Translators: a game without a time limit, with one life and so on.
            Ok(setup) => {
                self.rules.set_subtitle(&rules(&setup).unwrap_or_else(|| tr("Usual rules")))
            }
            Err(missing) => {
                self.rules.set_subtitle(&missing);
                self.rules.set_expanded(true); // Where it can be entered.
            }
        }
    }

    /// Calls back after every change. "World" and the continents follow each other.
    fn connect_changed(self: &Rc<Self>, changed: impl Fn() + 'static) {
        let changed = Rc::new(changed);
        let following = Rc::new(Cell::new(false));
        for (_, button) in self.topics.iter().chain(&self.nature) {
            let changed = changed.clone();
            button.connect_toggled(move |_| changed());
        }
        for (_, button) in &self.continents {
            button.connect_toggled(glib::clone!(
                #[strong]
                changed,
                #[strong]
                following,
                #[weak(rename_to = form)]
                self,
                move |_| {
                    if following.replace(true) {
                        return; // "World" was pressed and reports the change itself.
                    }
                    form.world.set_active(form.continents.iter().all(|(_, b)| b.is_active()));
                    following.set(false);
                    changed();
                }
            ));
        }
        self.world.connect_toggled(glib::clone!(
            #[strong]
            changed,
            #[strong]
            following,
            #[weak(rename_to = form)]
            self,
            move |world| {
                if following.replace(true) {
                    return;
                }
                form.continents.iter().for_each(|(_, b)| b.set_active(world.is_active()));
                following.set(false);
                changed();
            }
        ));
        let rows =
            [&self.map, &self.list, &self.which, &self.pick, &self.limit, &self.time, &self.lives];
        for row in rows {
            let changed = changed.clone();
            row.connect_selected_notify(move |_| changed());
        }
        for entry in [&self.number, &self.seconds, &self.life_count] {
            let changed = changed.clone();
            entry.connect_changed(move |_| changed());
        }
        self.repeat.connect_active_notify(glib::clone!(
            #[strong]
            changed,
            move |_| changed()
        ));
        self.rules.connect_expanded_notify(glib::clone!(
            #[strong]
            changed,
            move |_| changed()
        ));
        self.gray_out.connect_active_notify(move |_| changed());
    }
}

/// Scrolls along while a row on a page unfolds, as far as the row itself stays in view, until the player
/// scrolls back.
fn show_unfolded(row: &adw::ExpanderRow, page: &gtk::Box, scroll: &gtk::Adjustment) {
    let follows = Rc::new(Cell::new(false));
    row.connect_expanded_notify(glib::clone!(
        #[strong]
        follows,
        move |row| follows.set(row.is_expanded())
    ));
    let (weak_row, weak_page) = (row.downgrade(), page.downgrade());
    let goal = Rc::new(move |scroll: &gtk::Adjustment| {
        let top = weak_row.upgrade()?.compute_bounds(&weak_page.upgrade()?)?.y();
        Some((scroll.upper() - scroll.page_size()).min(top.into()))
    });
    scroll.connect_value_changed(glib::clone!(
        #[strong]
        follows,
        #[strong]
        goal,
        move |scroll| {
            // Another size of the window also changes it, but never to less than this.
            if goal(scroll).is_some_and(|goal| scroll.value() < goal - 1.0) {
                follows.set(false);
            }
        }
    ));
    scroll.connect_changed(move |scroll| {
        if !follows.get() {
            return;
        }
        // The page is being laid out, and would not be again for a change now.
        glib::idle_add_local_once(glib::clone!(
            #[weak]
            scroll,
            #[strong]
            follows,
            #[strong]
            goal,
            move || {
                let goal = goal(&scroll).filter(|_| follows.get());
                if let Some(goal) = goal.filter(|goal| scroll.value() < *goal) {
                    scroll.set_value(goal);
                }
            }
        ));
    });
}

/// Asks what to play, starting from the `last` game.
pub fn present(
    parent: &impl IsA<gtk::Widget>,
    last: &Setup,
    catalogs: Catalogs,
    settings: &gio::Settings,
    progress: Progress,
    start: impl Fn(Setup) + 'static,
) {
    let form = Rc::new(Form::new(last, catalogs.years()));
    let text =
        gtk::Label::builder().xalign(0.0).hexpand(true).wrap(true).css_classes(["numeric"]).build();
    let button = gtk::Button::builder()
        .label(tr("_Start"))
        .use_underline(true)
        .valign(gtk::Align::Center)
        .css_classes(["pill", "suggested-action"])
        .build();
    let update = glib::clone!(
        #[weak]
        form,
        #[weak]
        text,
        #[weak]
        button,
        #[strong]
        settings,
        move || {
            let catalog = catalogs.of_year(form.year());
            form.tidy(&catalog.topics());
            let setup = form.setup();
            let best = setup.as_ref().map(|s| settings::best(&settings, &catalog.key(s)));
            let setup = setup.as_ref().map_err(Clone::clone);
            let (line, can_start) = summary(catalog, setup, &progress, best.unwrap_or_default());
            text.set_label(&line);
            button.set_sensitive(can_start);
        }
    );
    let custom = [
        (&form.limit, &form.number, custom_row(&LIMITS)),
        (&form.time, &form.seconds, custom_row(&SECONDS)),
        (&form.lives, &form.life_count, CUSTOM_LIVES_ROW),
    ];
    for (row, entry, custom) in custom {
        row.connect_selected_notify(glib::clone!(
            #[weak]
            entry,
            move |row| {
                if row.selected() == custom {
                    // The list gives the focus back to its row when it closes, right after this.
                    glib::idle_add_local_once(move || {
                        entry.grab_focus();
                    });
                }
            }
        ));
    }

    let page = form.page();
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .child(&page)
        .build();
    show_unfolded(&form.rules, &page, &scroll.vadjustment());
    let bottom = gtk::Box::builder()
        .spacing(12)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(18)
        .margin_end(18)
        .build();
    bottom.append(&text);
    bottom.append(&button);
    let view = adw::ToolbarView::builder()
        .content(&scroll)
        .bottom_bar_style(adw::ToolbarStyle::RaisedBorder)
        .build();
    view.add_top_bar(&adw::HeaderBar::new());
    view.add_bottom_bar(&bottom);
    // The dialog does not grow later, so there has to be room for the rows that are hidden at first.
    let (_, height, _, _) = view.measure(gtk::Orientation::Vertical, WIDTH);
    update();
    form.connect_changed(update);
    let dialog = adw::Dialog::builder()
        .title(tr("Custom Game"))
        .content_width(WIDTH)
        .content_height(height)
        .child(&view)
        .default_widget(&button)
        .build();
    button.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        #[strong]
        settings,
        // The button keeps the form for as long as the dialog is there.
        #[strong]
        form,
        move |_| {
            let Ok(setup) = form.setup() else { return };
            settings::set_game(&settings, &setup);
            dialog.close();
            start(setup);
        }
    ));
    dialog.present(Some(parent));
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::fixtures::playable_world;
    use atlas_core::history::Known;

    /// Of a player who has not played yet, unless they have to know something.
    fn summary(catalog: &Catalog, setup: Result<&Setup, String>, best: Score) -> (String, bool) {
        super::summary(catalog, setup, &Progress::default(), best)
    }

    /// No score yet.
    const NONE: Score = Score { points: 0, millis: None };

    /// Two places in Africa, two in Europe. A famous lake in Africa, and one that is not.
    fn catalog() -> Catalog {
        let mut w = playable_world();
        w.features[1].name = "Pond".into();
        w.features[1].rank = 5;
        for (place, key) in w.places.iter_mut().zip(["KEN", "TZA", "FRA", "DEU"]) {
            place.key = key.into();
        }
        w.places[2].facts.capital = None;
        Catalog::new(&w)
    }

    fn setup() -> Setup {
        Setup {
            topics: vec![Topic::Location],
            list: CountryList::Iso,
            continents: Continent::ALL.to_vec(),
            country: None,
            limit: None,
            gray_out: true,
            famous: true,
            year: None,
            seconds: None,
            lives: Some(1),
            repeat: false,
            pick: Pick::Random,
        }
    }

    #[test]
    fn rules_say_what_is_unusual() {
        assert_eq!(rules(&setup()), None);
        let hard = Setup { lives: Some(3), seconds: Some(10), ..setup() };
        assert_eq!(rules(&hard).as_deref(), Some("3 lives · 10 seconds"));
        let short = Setup { limit: Some(20), gray_out: false, ..setup() };
        assert_eq!(rules(&short).as_deref(), Some("20 questions · Places stay coloured"));
        let mistakes = Setup { pick: Pick::Mistakes, lives: Some(3), ..setup() };
        assert_eq!(rules(&mistakes), None, "lives mean nothing");
        let endless = Setup { lives: None, ..setup() };
        assert_eq!(rules(&endless).as_deref(), Some("Unlimited lives"));
        let repeat = Setup { lives: Some(3), repeat: true, ..setup() };
        assert_eq!(rules(&repeat).as_deref(), Some("Mistakes are repeated"));
        let both = Setup { repeat: true, ..mistakes };
        assert_eq!(rules(&both), None, "the choice of questions says so");
    }

    #[test]
    fn lives_are_a_choice_or_a_number() {
        let saved = [Some(1), Some(3), Some(5), Some(10), None, Some(99)];
        assert_eq!(saved.map(lives_row), [0, 1, 2, 3, 4, 5]);
        for (row, lives) in (0..).zip(saved) {
            assert_eq!(chosen_lives(row, "99"), Some(lives));
        }
        assert_eq!(chosen_lives(5, "500"), Some(Some(99)));
        assert_eq!(["", "0"].map(|typed| chosen_lives(5, typed)), [None, None]);
    }

    fn parse_questions(text: &str) -> Option<u32> {
        parse_number(text, 99_999)
    }

    #[test]
    fn a_limit_is_a_whole_number_above_zero() {
        assert_eq!(["10", " 25 ", "99999"].map(parse_questions), [Some(10), Some(25), Some(99999)]);
        let huge = ["100000", "99999999999999999999"].map(parse_questions);
        assert_eq!(huge, [Some(99999); 2], "more than there are is all of them");
        for wrong in ["", "0", "000", "-5", "ten", "1.5"] {
            assert_eq!(parse_questions(wrong), None, "{wrong}");
        }
        assert_eq!(parse_number("9999", 3600), Some(3600));
    }

    #[test]
    fn the_summary_tells_how_many_questions_there_will_be() {
        let of = |limit, points| {
            let best = Score { points, millis: None };
            summary(&catalog(), Ok(&Setup { limit, ..setup() }), best)
        };
        assert_eq!(of(None, 0), ("4 questions".into(), true));
        assert_eq!(of(Some(3), 0), ("3 of 4 questions".into(), true));
        assert_eq!(of(Some(4), 0), ("4 questions".into(), true));
        assert_eq!(of(Some(500), 0), ("4 questions".into(), true));
        assert_eq!(of(None, 2), ("4 questions · Best: 2".into(), true));
        let timed = Score { points: 55, millis: Some(250_000) };
        let line = summary(&catalog(), Ok(&setup()), timed).0;
        assert_eq!(line, "4 questions · Best: 55 in 4:10");
        let one =
            Setup { topics: vec![Topic::Capital], continents: vec![Continent::Europe], ..setup() };
        assert_eq!(summary(&catalog(), Ok(&one), NONE), ("1 question".into(), true));
    }

    #[test]
    fn the_summary_counts_mistakes() {
        let mut progress = Progress::default();
        let of = |progress: &Progress, continents: &[Continent], limit| {
            let continents = continents.to_vec();
            let setup = Setup { pick: Pick::Mistakes, continents, limit, ..setup() };
            super::summary(&catalog(), Ok(&setup), progress, Score { points: 9, millis: None })
        };
        let none = ("No mistakes to practise here".to_string(), false);
        assert_eq!(of(&progress, &Continent::ALL, None), none);
        for id in ["find-places:KEN", "find-places:TZA"] {
            progress.note(id, false, 0);
        }
        assert_eq!(of(&progress, &Continent::ALL, None), ("2 questions".into(), true));
        assert_eq!(of(&progress, &Continent::ALL, Some(1)), ("1 of 2 questions".into(), true));
        assert_eq!(of(&progress, &[Continent::Europe], None), none);
        let empty = of(&progress, &[Continent::Antarctica], None);
        assert_eq!(empty, ("There is nothing to ask here".into(), false));
    }

    #[test]
    fn the_summary_counts_natural_places() {
        let of = |topics: &[Topic], famous| {
            let continents = vec![Continent::Africa];
            let setup = Setup { topics: topics.to_vec(), continents, famous, ..setup() };
            summary(&catalog(), Ok(&setup), NONE).0
        };
        let lakes = Topic::Nature(Group::Lakes);
        assert_eq!(of(&[lakes], true), "1 question");
        assert_eq!(of(&[lakes], false), "2 questions");
        assert_eq!(of(&[lakes, Topic::Location], false), "4 questions");
    }

    #[test]
    fn the_summary_tells_what_is_missing() {
        let of = |setup: Setup| summary(&catalog(), Ok(&setup), Score { points: 9, millis: None });
        let no = |text: &str| (text.to_string(), false);
        let what = "Enter a number of seconds";
        assert_eq!(summary(&catalog(), Err(what.into()), NONE), no(what));
        let nothing = Setup { topics: vec![], continents: vec![], ..setup() };
        assert_eq!(of(nothing), no("Choose what to guess"));
        let nowhere = Setup { continents: vec![], ..setup() };
        assert_eq!(of(nowhere), no("Choose where to play"));
        let empty = Setup { continents: vec![Continent::Antarctica], ..setup() };
        assert_eq!(of(empty), no("There is nothing to ask here"));
    }

    #[test]
    fn a_saved_limit_is_a_choice_or_a_number() {
        assert_eq!(choice_row(&LIMITS, None), 0);
        assert_eq!([10, 20, 50, 100].map(|n| choice_row(&LIMITS, Some(n))), [1, 2, 3, 4]);
        assert_eq!(choice_row(&LIMITS, Some(25)), 5);
        assert_eq!([5, 10, 20, 30, 60].map(|n| choice_row(&SECONDS, Some(n))), [1, 2, 3, 4, 5]);
        assert_eq!(choice_row(&SECONDS, Some(15)), 6);
    }

    #[test]
    fn a_row_means_a_number() {
        assert_eq!(chosen(&SECONDS, 0, "", 3600), Some(None));
        assert_eq!(chosen(&SECONDS, 2, "", 3600), Some(Some(10)), "nothing has to be typed");
        assert_eq!(chosen(&SECONDS, 6, "15", 3600), Some(Some(15)));
        assert_eq!(chosen(&SECONDS, 6, "", 3600), None);
    }

    #[test]
    fn only_choices_that_matter_on_the_map_are_shown() {
        let lakes = Topic::Nature(Group::Lakes);
        let all = &Topic::COUNTRIES[..];
        let today =
            Parts { nature: true, continents: true, flag: true, capital: true, ..Parts::default() };
        assert_eq!(visible(None, &[], all), today);
        assert_eq!(visible(None, &[Topic::Flag], all), Parts { list: true, ..today });
        assert_eq!(visible(None, &[lakes], all), Parts { which_ones: true, ..today });
        for ticked in [&[][..], &[lakes, Topic::Flag]] {
            assert_eq!(visible(Some(-500), ticked, &[Topic::Location]), Parts::default());
            let capitals = visible(Some(-500), ticked, &[Topic::Location, Topic::Capital]);
            assert_eq!(capitals, Parts { capital: true, ..Parts::default() });
            let modern = Parts { continents: true, flag: true, capital: true, ..Parts::default() };
            assert_eq!(visible(Some(1914), ticked, all), modern);
        }
    }

    fn states(count: usize, capital: bool) -> Vec<Known> {
        vec![Known { name: "Rome".into(), continents: vec![], capital, flag: false }; count]
    }

    #[test]
    fn the_summary_counts_old_states() {
        let catalog = Catalog::of_year(1279, &states(121, false));
        let nothing = Setup { topics: vec![], continents: vec![], ..setup() };
        for topics in [vec![], vec![Topic::Flag], vec![Topic::Capital, Topic::Location]] {
            let old = Setup { year: Some(1279), topics, ..nothing.clone() };
            assert_eq!(summary(&catalog, Ok(&old), NONE), ("121 questions".into(), true));
        }
        let modern = Setup { year: Some(1914), ..nothing };
        assert_eq!(summary(&catalog, Ok(&modern), NONE), ("Choose where to play".into(), false));
    }

    #[test]
    fn what_an_old_map_does_not_have_has_to_be_replaced() {
        let catalog = Catalog::of_year(1279, &states(121, true));
        let of = |topics| {
            let old = Setup { year: Some(1279), topics, ..setup() };
            summary(&catalog, Ok(&old), NONE)
        };
        assert_eq!(of(vec![Topic::Flag]), ("Choose what to guess".into(), false));
        assert_eq!(of(vec![Topic::Flag, Topic::Capital]), ("121 questions".into(), true));
        assert_eq!(of(Topic::COUNTRIES.to_vec()), ("242 questions".into(), true));
    }
}
