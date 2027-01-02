//! The menu that sets up a game.

use std::cell::{Cell, OnceCell, RefCell};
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
use crate::country_row::{CountryRow, checked_text};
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

/// What a game can be about. Each has a tab of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum About {
    Countries,
    Subdivisions,
    Nature,
}

impl About {
    const ALL: [Self; 3] = [Self::Countries, Self::Subdivisions, Self::Nature];

    /// The name of the toggle.
    fn id(self) -> &'static str {
        match self {
            Self::Countries => "countries",
            Self::Subdivisions => "subdivisions",
            Self::Nature => "nature",
        }
    }

    fn name(self) -> String {
        match self {
            Self::Countries => tr("Countries"),
            Self::Subdivisions => topic_name(Topic::Subdivision),
            // Translators: seas, rivers, mountains and so on.
            Self::Nature => tr("Nature"),
        }
    }

    fn has(self, topic: Topic) -> bool {
        self == match topic {
            Topic::Location | Topic::Flag | Topic::Capital => Self::Countries,
            Topic::Subdivision => Self::Subdivisions,
            Topic::Nature(_) => Self::Nature,
        }
    }

    /// The tab for a game. One that mixes countries and nature, as older versions could, is about countries.
    /// So are all games on old maps.
    fn of(setup: &Setup, can_have_units: bool) -> Self {
        if can_have_units && setup.has_units() {
            return Self::Subdivisions;
        }
        let has_nature = setup.topics.iter().any(|topic| Self::Nature.has(*topic));
        match has_nature && !setup.has_countries() && setup.year.is_none() {
            true => Self::Nature,
            false => Self::Countries,
        }
    }
}

/// The game that the menu begins with, together with what was ticked in the other tabs the last time, unless
/// the game says so itself.
fn recalled(last: &Setup, about: About, ticked: &[Topic], year: Option<i32>) -> Setup {
    let mut setup = last.clone();
    for other in [About::Countries, About::Nature] {
        if other != about && !last.topics.iter().any(|topic| other.has(*topic)) {
            setup.topics.extend(ticked.iter().filter(|topic| other.has(**topic)));
        }
    }
    if about != About::Countries {
        setup.year = last.year.or(year);
    }
    setup
}

/// A game that would ask about more subdivisions than `MANY` is offered with only `FEW`.
const MANY: usize = 200;
const FEW: u32 = 50;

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
    /// The choice of the map and of what to ask about countries.
    countries: bool,
    /// Set for subdivisions, which have no old maps and no topics. A single country can be chosen.
    units: bool,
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

/// `ticked` may have topics that are hidden. `on_map` are those that the map has questions about. The year only
/// matters for countries.
fn visible(about: About, year: Option<i32>, ticked: &[Topic], on_map: &[Topic]) -> Parts {
    let is_ticked = ticked.iter().any(|topic| about.has(*topic));
    match about {
        About::Countries => {}
        About::Subdivisions => {
            return Parts { units: true, continents: true, ..Parts::default() };
        }
        About::Nature => {
            let nature = Parts { nature: true, continents: true, ..Parts::default() };
            return Parts { which_ones: is_ticked, ..nature };
        }
    }
    let Some(year) = year else {
        return Parts {
            countries: true,
            list: is_ticked,
            continents: true,
            flag: true,
            capital: true,
            ..Parts::default()
        };
    };
    Parts {
        countries: true,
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
    let asked = catalog.effective(setup);
    if asked.topics.is_empty() {
        return missing(tr("Choose what to guess"));
    }
    if asked.continents.is_empty() {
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

/// Whether all of many questions would be asked, which the player may not expect.
fn asks_many(catalog: &Catalog, setup: &Setup, progress: &Progress) -> bool {
    setup.has_units() && setup.limit.is_none() && catalog.asked(setup, progress).len() > MANY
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
    /// Countries, subdivisions once these are counted, or nature.
    kind: adw::ToggleGroup,
    /// The first row is today, then come the years.
    map: adw::ComboRow,
    map_frame: gtk::ListBox,
    years: Vec<i32>,
    /// Says "Countries" or "States".
    countries: gtk::Label,
    /// Whether the player ticked "Location", while a map that has nothing else to ask keeps it ticked.
    own_location: Cell<Option<bool>>,
    topics_section: gtk::Box,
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
    /// Asks about the subdivisions of one country instead.
    one: gtk::ToggleButton,
    /// What the player ticked of the continents, while one country takes their place.
    own_continents: RefCell<Option<Vec<Continent>>>,
    /// Set while choices of places follow each other, so that only the first reports the change.
    following: Cell<bool>,
    /// There once the units are counted.
    country: OnceCell<CountryRow>,
    country_frame: gtk::ListBox,
    /// How many of the chosen countries are not fully checked.
    checked: gtk::Label,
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
    /// Begins with the last game, which may also have topics for the other tabs. The country is still to be offered.
    fn new(last: &Setup, about: About, catalogs: &Catalogs) -> Self {
        let years = catalogs.years();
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
        let has_units = about == About::Subdivisions;
        let kind = adw::ToggleGroup::new();
        // Translators: what is chosen with "Countries", "Subdivisions" and "Nature".
        let label = tr("What to Play");
        let labelled: &gtk::Widget = kind.upcast_ref();
        labelled.update_property(&[gtk::accessible::Property::Label(&label)]);
        for about in About::ALL {
            kind.add(adw::Toggle::builder().name(about.id()).label(about.name()).build());
        }
        kind.set_active_name(Some(about.id()));
        let is_one = has_units && last.country.is_some();
        let has = |c: &Continent| !is_one && last.continents.contains(c);
        // Translators: all continents.
        let world = choice(tr("World"), Continent::offered(has_units).iter().all(has));
        let continents = Continent::ALL.map(|c| (c, choice(continent_name(c), has(&c))));
        // Translators: a game about the subdivisions of a country that is chosen next, and not of continents.
        let one = choice(tr("One Country"), is_one);
        let buttons = continents.iter().map(|(_, button)| button);
        let places = choices(std::iter::once(&world).chain(buttons).chain([&one]));
        let country_frame = rows(&[]);
        country_frame.set_visible(false);
        let checked = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .visible(false)
            .css_classes(["caption", "dimmed"])
            .build();
        // Translators: heading for the choice of continents.
        let places_section = section(
            &heading(tr("Where")),
            &[places.upcast_ref(), country_frame.upcast_ref(), checked.upcast_ref()],
        );
        let countries = heading(tr("Countries"));
        let list_frame = rows(&[list.upcast_ref()]);
        let topics_section = section(
            &countries,
            &[choices(topics.iter().map(|(_, b)| b)).upcast_ref(), list_frame.upcast_ref()],
        );
        let row = years.iter().position(|y| Some(*y) == last.year).map_or(0, |i| i + 1);
        let map = noted(tr("Map"), map_choices(&years), row as u32);
        Self {
            kind,
            map_frame: rows(&[map.upcast_ref()]),
            map,
            years,
            countries,
            own_location: Cell::new(None),
            topics_section,
            nature_section,
            places_section,
            topics,
            nature,
            which_frame,
            which,
            list_frame,
            list,
            world,
            continents,
            one,
            own_continents: RefCell::new(is_one.then(|| last.continents.clone())),
            following: Cell::new(false),
            country: OnceCell::new(),
            country_frame,
            checked,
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
        page.append(&self.kind);
        if !self.years.is_empty() {
            page.append(&self.map_frame);
        }
        page.append(&self.topics_section);
        page.append(&self.nature_section);
        page.append(&self.places_section);
        // Translators: heading for which questions a game asks, and its rules.
        page.append(&section(&heading(tr("Game")), &[game.upcast_ref()]));
        page
    }

    /// The height that the page needs for the highest of the tabs, as `measure` tells for the one that is shown.
    fn greatest_height(&self, measure: impl Fn() -> i32) -> i32 {
        let heights = About::ALL.map(|about| {
            self.show_sections(about);
            measure()
        });
        heights.into_iter().max().unwrap_or_default()
    }

    fn show_sections(&self, about: About) {
        self.map_frame.set_visible(about == About::Countries);
        self.topics_section.set_visible(about == About::Countries);
        self.nature_section.set_visible(about == About::Nature);
    }

    /// The tab that is open.
    fn about(&self) -> About {
        let name = self.kind.active_name();
        let open = About::ALL.into_iter().find(|about| Some(about.id()) == name.as_deref());
        open.unwrap_or(About::Countries)
    }

    fn has_units(&self) -> bool {
        self.about() == About::Subdivisions
    }

    /// Lets the player choose subdivisions, beginning with this country. `changed` is told of another one.
    fn offer_units(&self, catalogs: &Catalogs, chosen: Option<&str>, changed: &Rc<dyn Fn()>) {
        let row = CountryRow::new(&catalogs.playable(), chosen);
        let changed = changed.clone();
        row.root.connect_selected_notify(move |_| changed());
        self.country_frame.append(&row.root);
        let _ = self.country.set(row);
        self.enable_units(true, "");
    }

    fn enable_units(&self, is_enabled: bool, why_not: &str) {
        if let Some(toggle) = self.kind.toggle_by_name(About::Subdivisions.id()) {
            toggle.set_enabled(is_enabled);
            toggle.set_tooltip(why_not);
        }
    }

    /// The year of the chosen map, or nothing for today's. Only games about countries use it.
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

    /// What the player ticked in any tab, also if that is hidden.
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

    /// Unticks the continents while one country takes their place, and ticks them again afterwards.
    fn fix_places(&self) {
        let is_one = self.has_units() && self.one.is_active();
        let own = self.own_continents.take();
        let ticked = match &own {
            Some(own) if !is_one => own.clone(),
            None if is_one => vec![],
            _ => on(&self.continents),
        };
        self.own_continents.replace(is_one.then(|| own.unwrap_or_else(|| on(&self.continents))));
        self.continents.iter().for_each(|(c, button)| button.set_active(ticked.contains(c)));
        self.fix_world();
    }

    /// The continents were ticked instead of one country, which is hidden and stays in games about all else.
    fn leave_country(&self) {
        if !self.has_units() {
            return;
        }
        if let Some(own) = self.own_continents.take() {
            let offered = Continent::offered(true);
            let hidden = self.continents.iter().filter(|(c, _)| !offered.contains(c));
            hidden.for_each(|(c, button)| button.set_active(own.contains(c)));
        }
        self.one.set_active(false);
    }

    /// Ticks "World" if all continents are that can be seen.
    fn fix_world(&self) {
        let offered = Continent::offered(self.has_units());
        let mut seen = self.continents.iter().filter(|(c, _)| offered.contains(c));
        self.world.set_active(seen.all(|(_, button)| button.is_active()));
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
        let is_one = self.has_units() && self.one.is_active();
        let own_continents = self.own_continents.borrow().clone();
        let about = self.about();
        let mut topics = self.ticked();
        topics.push(Topic::Subdivision);
        topics.retain(|topic| about.has(*topic));
        Ok(Setup {
            topics,
            list: CountryList::ALL.get(self.list.selected() as usize).copied().unwrap_or_default(),
            continents: own_continents.unwrap_or_else(|| on(&self.continents)),
            country: self.country.get().filter(|_| is_one).and_then(CountryRow::key),
            limit,
            gray_out: self.gray_out.is_active(),
            famous: self.which.selected() == 0,
            year: self.year().filter(|_| about == About::Countries),
            seconds,
            lives,
            repeat: self.repeat.is_active(),
            pick: self.pick(),
        })
    }

    /// Shows only the choices that matter.
    fn tidy(&self, catalogs: &Catalogs) {
        let on_map = catalogs.of_year(self.year()).topics();
        let about = self.about();
        let parts = visible(about, self.year(), &self.ticked(), &on_map);
        if parts.countries {
            self.fix_location(self.year().is_some() && !parts.flag && !parts.capital);
        }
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
        self.show_sections(about);
        self.list_frame.set_visible(parts.list);
        self.which_frame.set_visible(parts.which_ones);
        self.places_section.set_visible(parts.continents);
        for (continent, button) in &self.continents {
            button.set_visible(Continent::offered(parts.units).contains(continent));
        }
        self.one.set_visible(parts.units);
        let is_one = parts.units && self.one.is_active();
        self.country_frame.set_visible(is_one);
        self.pick.set_subtitle(&pick_text(self.pick()));
        self.lives.set_visible(!self.repeats());
        let has_own_lives = self.lives.selected() == CUSTOM_LIVES_ROW;
        self.life_count.set_visible(has_own_lives && !self.repeats());
        self.repeat.set_visible(self.pick() != Pick::Mistakes);
        self.number.set_visible(self.limit.selected() == custom_row(&LIMITS));
        self.seconds.set_visible(self.time.selected() == custom_row(&SECONDS));
        let setup = self.setup();
        // The row of the country says so itself.
        let of_several = setup.as_ref().ok().filter(|_| parts.units && !is_one);
        let checked = of_several.and_then(|setup| checked_text(setup, &catalogs.playable()));
        self.checked.set_visible(checked.is_some());
        self.checked.set_label(&checked.unwrap_or_default());
        match setup {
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

    /// Changes choices of places that follow another one, unless that one follows itself.
    fn follow(&self, change: impl FnOnce(&Self), changed: &Rc<dyn Fn()>) {
        if self.following.replace(true) {
            return; // What was pressed reports the change itself.
        }
        change(self);
        self.following.set(false);
        changed();
    }

    /// Calls back after every change. "World", the continents and one country follow each other.
    fn connect_changed(self: &Rc<Self>, changed: &Rc<dyn Fn()>) {
        for (_, button) in self.topics.iter().chain(&self.nature) {
            let changed = changed.clone();
            button.connect_toggled(move |_| changed());
        }
        let follow = |button: &gtk::ToggleButton, change: fn(&Self, bool)| {
            button.connect_toggled(glib::clone!(
                #[strong]
                changed,
                #[weak(rename_to = form)]
                self,
                move |button| form.follow(|form| change(form, button.is_active()), &changed)
            ));
        };
        for (_, button) in &self.continents {
            follow(button, |form, is_ticked| {
                if is_ticked {
                    form.leave_country();
                }
                form.fix_world();
            });
        }
        follow(&self.world, |form, is_ticked| {
            if is_ticked {
                form.leave_country();
            }
            let offered = Continent::offered(form.has_units());
            let seen = form.continents.iter().filter(|(c, _)| offered.contains(c));
            seen.for_each(|(_, button)| button.set_active(is_ticked));
        });
        follow(&self.one, |form, _| form.fix_places());
        self.kind.connect_active_name_notify(glib::clone!(
            #[strong]
            changed,
            #[weak(rename_to = form)]
            self,
            move |_| form.follow(Self::fix_places, &changed)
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
        self.gray_out.connect_active_notify(glib::clone!(
            #[strong]
            changed,
            move |_| changed()
        ));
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

/// Asks what to play, starting from the `last` game. If units are not counted yet, `counted` waits for the
/// catalogs that have them, or that still do not if they cannot be read.
pub fn present(
    parent: &impl IsA<gtk::Widget>,
    last: &Setup,
    catalogs: Rc<Catalogs>,
    counted: impl Future<Output = Option<Rc<Catalogs>>> + 'static,
    settings: &gio::Settings,
    progress: Progress,
    start: impl Fn(Setup) + 'static,
) {
    let has_units = catalogs.has_units();
    let about = About::of(last, has_units);
    let (ticked, year) = settings::menu(settings);
    let form = Rc::new(Form::new(&recalled(last, about, &ticked, year), about, &catalogs));
    let catalogs = Rc::new(RefCell::new(catalogs));
    let text =
        gtk::Label::builder().xalign(0.0).hexpand(true).wrap(true).css_classes(["numeric"]).build();
    let button = gtk::Button::builder()
        .label(tr("_Start"))
        .use_underline(true)
        .valign(gtk::Align::Center)
        .css_classes(["pill", "suggested-action"])
        .build();
    // Translators: a button that sets the number of questions. {} is that number.
    let fewer = gtk::Button::builder()
        .label(trf("Ask only {}", &[&FEW.to_string()]))
        .valign(gtk::Align::Center)
        .visible(false)
        .css_classes(["flat"])
        .build();
    let update: Rc<dyn Fn()> = Rc::new(glib::clone!(
        #[weak]
        form,
        #[weak]
        text,
        #[weak]
        button,
        #[weak]
        fewer,
        #[strong]
        settings,
        #[strong]
        catalogs,
        move || {
            let catalogs = catalogs.borrow().clone();
            form.tidy(&catalogs);
            let setup = form.setup();
            let known = setup.as_ref().ok();
            let best = known.and_then(|setup| catalogs.key(setup));
            let best = best.map(|key| settings::best(&settings, &key)).unwrap_or_default();
            let catalog = known.map_or_else(|| catalogs.of_year(None), |setup| catalogs.of(setup));
            fewer.set_visible(known.is_some_and(|s| asks_many(catalog, s, &progress)));
            let setup = setup.as_ref().map_err(Clone::clone);
            let (line, can_start) = summary(catalog, setup, &progress, best);
            text.set_label(&line);
            button.set_sensitive(can_start);
        }
    ));
    fewer.connect_clicked(glib::clone!(
        #[weak]
        form,
        #[weak]
        button,
        move |_| {
            form.limit.set_selected(choice_row(&LIMITS, Some(FEW)));
            button.grab_focus(); // This one is gone.
        }
    ));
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
    bottom.append(&fewer);
    bottom.append(&button);
    let view = adw::ToolbarView::builder()
        .content(&scroll)
        .bottom_bar_style(adw::ToolbarStyle::RaisedBorder)
        .build();
    view.add_top_bar(&adw::HeaderBar::new());
    view.add_bottom_bar(&bottom);
    // The dialog does not grow later, so there has to be room for the rows that are hidden at first.
    let height = form.greatest_height(|| view.measure(gtk::Orientation::Vertical, WIDTH).1);
    form.connect_changed(&update);
    if has_units {
        form.offer_units(&catalogs.borrow(), last.country.as_deref(), &update);
    } else {
        form.enable_units(false, "");
        glib::spawn_future_local(glib::clone!(
            #[weak]
            form,
            #[strong]
            update,
            async move {
                let Some(counted) = counted.await else { return };
                if counted.has_units() {
                    form.offer_units(&counted, None, &update);
                    catalogs.replace(counted);
                } else {
                    form.enable_units(false, &tr("The file of subdivisions cannot be read"));
                }
            }
        ));
    }
    update();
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
            settings::set_menu(&settings, &form.ticked(), form.year());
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
        let visible = |year, ticked: &[Topic], on_map: &[Topic]| {
            super::visible(About::Countries, year, ticked, on_map)
        };
        let old = Parts { countries: true, ..Parts::default() };
        let today = Parts { continents: true, flag: true, capital: true, ..old };
        assert_eq!(visible(None, &[], all), today);
        assert_eq!(visible(None, &[lakes], all), today, "it is ticked in another tab");
        assert_eq!(visible(None, &[Topic::Flag], all), Parts { list: true, ..today });
        for ticked in [&[][..], &[lakes, Topic::Flag]] {
            assert_eq!(visible(Some(-500), ticked, &[Topic::Location]), old);
            let capitals = visible(Some(-500), ticked, &[Topic::Location, Topic::Capital]);
            assert_eq!(capitals, Parts { capital: true, ..old });
            assert_eq!(visible(Some(1914), ticked, all), today);
        }
    }

    #[test]
    fn visible_choices_for_nature() {
        let nature = Parts { nature: true, continents: true, ..Parts::default() };
        for year in [None, Some(-500), Some(1914)] {
            let of = |ticked: &[Topic]| visible(About::Nature, year, ticked, &[Topic::Location]);
            assert_eq!(of(&[Topic::Flag]), nature, "{year:?}");
            let some = of(&[Topic::Flag, Topic::Nature(Group::Lakes)]);
            assert_eq!(some, Parts { which_ones: true, ..nature }, "{year:?}");
        }
    }

    #[test]
    fn every_game_has_a_tab() {
        use About::*;
        let lakes = Topic::Nature(Group::Lakes);
        let of = |topics: &[Topic], year| {
            let setup = Setup { topics: topics.to_vec(), year, ..setup() };
            [true, false].map(|can_have_units| About::of(&setup, can_have_units))
        };
        assert_eq!(of(&[Topic::Flag], None), [Countries; 2]);
        assert_eq!(of(&[lakes], None), [Nature; 2]);
        assert_eq!(of(&[lakes, Topic::Flag], None), [Countries; 2], "a mixed one");
        assert_eq!(of(&[lakes], Some(1279)), [Countries; 2], "old maps have no nature");
        assert_eq!(of(&[], None), [Countries; 2]);
        assert_eq!(of(&[Topic::Subdivision], None), [Subdivisions, Countries]);
        assert_eq!(of(&[lakes, Topic::Subdivision], None), [Subdivisions, Nature]);
    }

    #[test]
    fn the_menu_recalls_the_other_tabs() {
        let (lakes, seas) = (Topic::Nature(Group::Lakes), Topic::Nature(Group::Seas));
        let of = |topics: &[Topic], year| {
            let last = Setup { topics: topics.to_vec(), year, ..setup() };
            let about = About::of(&last, true);
            let all = recalled(&last, about, &[Topic::Capital, seas], Some(1914));
            (all.topics, all.year)
        };
        assert_eq!(of(&[Topic::Flag], None), (vec![Topic::Flag, seas], None));
        assert_eq!(of(&[Topic::Flag], Some(1279)), (vec![Topic::Flag, seas], Some(1279)));
        assert_eq!(of(&[lakes], None), (vec![lakes, Topic::Capital], Some(1914)));
        let mixed = vec![Topic::Flag, lakes];
        assert_eq!(of(&mixed, None), (mixed, None), "it says everything itself");
        let units = vec![Topic::Subdivision, Topic::Capital, seas];
        assert_eq!(of(&[Topic::Subdivision], None), (units, Some(1914)));
    }

    #[test]
    fn visible_choices_for_units() {
        let lakes = Topic::Nature(Group::Lakes);
        let units = Parts { units: true, continents: true, ..Parts::default() };
        for year in [None, Some(-500), Some(1914)] {
            for hidden in [&[][..], &[lakes, Topic::Flag]] {
                let of_units = visible(About::Subdivisions, year, hidden, &Topic::COUNTRIES);
                assert_eq!(of_units, units, "{year:?}");
            }
        }
    }

    /// As many units in France as in Kenya.
    fn units(each: usize) -> Catalog {
        let playable = |key: &str| atlas_core::setup::Playable {
            key: key.into(),
            is_checked: true,
            units: (0..each).map(|n| format!("{key}-{n}")).collect(),
        };
        Catalog::of_units(&["KEN", "FRA"].map(playable))
    }

    fn about_units(country: Option<&str>, continents: &[Continent]) -> Setup {
        let country = country.map(Into::into);
        // What is hidden makes no difference.
        let (topics, year) = (vec![Topic::Flag, Topic::Subdivision], Some(1279));
        Setup { topics, year, country, continents: continents.to_vec(), ..setup() }
    }

    #[test]
    fn the_summary_counts_units() {
        let of = |setup: Setup| summary(&units(3), Ok(&setup), NONE);
        assert_eq!(of(about_units(None, &Continent::ALL)), ("6 questions".into(), true));
        assert_eq!(of(about_units(Some("KEN"), &[])), ("3 questions".into(), true));
        for nowhere in [&[][..], &[Continent::Antarctica]] {
            assert_eq!(of(about_units(None, nowhere)), ("Choose where to play".into(), false));
        }
    }

    #[test]
    fn fewer_of_many_units_are_offered() {
        let progress = Progress::default();
        let of = |each, setup: &Setup| asks_many(&units(each), setup, &progress);
        let world = about_units(None, &Continent::ALL);
        assert!(of(101, &world) && !of(100, &world), "more than 200");
        assert!(!of(101, &about_units(Some("KEN"), &Continent::ALL)));
        assert!(!of(101, &Setup { limit: Some(50), ..world.clone() }), "fewer are asked");
        assert!(!of(101, &Setup { pick: Pick::Mistakes, ..world }), "there are none");
        let states = Catalog::of_year(1279, &states(500, false));
        assert!(!asks_many(&states, &Setup { year: Some(1279), ..setup() }, &progress));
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
