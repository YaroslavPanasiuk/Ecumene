//! The menu that sets up a game.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use atlas_core::continents::Continent;
use atlas_core::geography::Group;
use atlas_core::history::YEARS_WITH_CONTINENTS;
use atlas_core::lists::CountryList;
use atlas_core::setup::{Catalog, Setup, Topic};
use gtk::{gio, glib};

use crate::advanced::{list_name, map_names};
use crate::i18n::{tr, trf};
use crate::settings;
use crate::store::Catalogs;

fn name(continent: Continent) -> String {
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

fn topic_name(topic: Topic) -> String {
    match topic {
        // Translators: a game about where countries are.
        Topic::Location => tr("Location"),
        Topic::Flag => tr("Flag"),
        Topic::Capital => tr("Capital"),
        Topic::Nature(group) => group_name(group),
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

/// The numbers of questions to choose from, between "All" and "Custom".
const LIMITS: [u32; 4] = [10, 20, 50, 100];
/// The row for a number that is typed.
const CUSTOM: u32 = LIMITS.len() as u32 + 1;

/// Of the dialog, in pixels.
const WIDTH: i32 = 460;

fn limit_row(limit: Option<u32>) -> u32 {
    let Some(limit) = limit else { return 0 };
    LIMITS.iter().position(|l| *l == limit).map_or(CUSTOM, |i| i as u32 + 1)
}

/// A number of questions as it is typed. Anything beyond what there can be is as good as the largest number.
fn parse_limit(text: &str) -> Option<u32> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Only numbers that are too large fail here.
    let number = text.parse().unwrap_or(u32::MAX).min(99_999);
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

/// How many questions the game will have or what is missing, and whether it can start. Without a setup, the
/// number of questions makes no sense.
fn summary(catalog: &Catalog, setup: Option<&Setup>, best: u32) -> (String, bool) {
    let missing = |text: String| (text, false);
    let Some(setup) = setup else { return missing(tr("Enter a number of questions")) };
    if catalog.effective(setup).topics.is_empty() {
        return missing(tr("Choose what to guess"));
    }
    if setup.has_continents() && setup.continents.is_empty() {
        return missing(tr("Choose where to play"));
    }
    let (total, available) = (catalog.total(setup), catalog.available(setup));
    let mut text = match (total, available) {
        (0, _) => return missing(tr("There is nothing to ask here")),
        (1, 1) => tr("1 question"),
        _ if total == available => trf("{} questions", &[&total.to_string()]),
        // Translators: such as "50 of 170 questions", if the player wants fewer than there are.
        _ => trf("{} of {} questions", &[&total.to_string(), &available.to_string()]),
    };
    if best > 0 {
        text = format!("{text} · {}", trf("Best: {}", &[&best.to_string()]));
    }
    (text, true)
}

fn choice(label: String, active: bool) -> gtk::ToggleButton {
    gtk::ToggleButton::builder().label(label).active(active).css_classes(["choice"]).build()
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
    limit: adw::ComboRow,
    number: adw::EntryRow,
    gray_out: adw::SwitchRow,
}

impl Form {
    /// `years` have a map.
    fn new(last: &Setup, years: Vec<i32>) -> Self {
        let combo = |title: String, names: Vec<String>, selected: u32| {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let model = gtk::StringList::new(&names);
            adw::ComboRow::builder().title(title).model(&model).selected(selected).build()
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
        let number = adw::EntryRow::builder()
            .title(tr("Number of Questions"))
            .input_purpose(gtk::InputPurpose::Digits)
            .text(last.limit.unwrap_or(25).to_string())
            .activates_default(true)
            .build();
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
        let continents = Continent::ALL.map(|c| (c, choice(name(c), last.continents.contains(&c))));
        let places = choices(std::iter::once(&world).chain(continents.iter().map(|(_, b)| b)));
        // Translators: heading for the choice of continents.
        let places_section = section(&heading(tr("Where")), &[places.upcast_ref()]);
        let row = years.iter().position(|y| Some(*y) == last.year).map_or(0, |i| i + 1);
        Self {
            map: combo(tr("Map"), map_names(&years), row as u32),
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
            limit: combo(tr("Questions"), limits, limit_row(last.limit)),
            number,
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
        let game =
            rows(&[self.limit.upcast_ref(), self.number.upcast_ref(), self.gray_out.upcast_ref()]);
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
        // Translators: heading for the rules of a game.
        page.append(&section(&heading(tr("Game")), &[game.upcast_ref()]));
        page
    }

    /// The year of the chosen map, or nothing for today's.
    fn year(&self) -> Option<i32> {
        self.years.get((self.map.selected() as usize).checked_sub(1)?).copied()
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

    /// What is chosen, or nothing if the number of questions makes no sense.
    fn setup(&self) -> Option<Setup> {
        let limit = match self.limit.selected() {
            0 => None,
            CUSTOM => Some(parse_limit(&self.number.text())?),
            row => LIMITS.get(row as usize - 1).copied(),
        };
        Some(Setup {
            topics: self.ticked(),
            list: CountryList::ALL.get(self.list.selected() as usize).copied().unwrap_or_default(),
            continents: on(&self.continents),
            limit,
            gray_out: self.gray_out.is_active(),
            famous: self.which.selected() == 0,
            year: self.year(),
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
        self.number.set_visible(self.limit.selected() == CUSTOM);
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
        for row in [&self.map, &self.list, &self.which, &self.limit] {
            let changed = changed.clone();
            row.connect_selected_notify(move |_| changed());
        }
        self.number.connect_changed(glib::clone!(
            #[strong]
            changed,
            move |_| changed()
        ));
        self.gray_out.connect_active_notify(move |_| changed());
    }
}

/// Asks what to play, starting from the last game.
pub fn present(
    parent: &impl IsA<gtk::Widget>,
    catalogs: Catalogs,
    settings: &gio::Settings,
    start: impl Fn(Setup) + 'static,
) {
    let form = Rc::new(Form::new(&settings::game(settings), catalogs.years()));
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
            let catalog = catalogs.of(form.year());
            form.tidy(&catalog.topics());
            let setup = form.setup();
            let best = setup.as_ref().map_or(0, |s| settings::best(&settings, &catalog.key(s)));
            let (line, can_start) = summary(catalog, setup.as_ref(), best);
            text.set_label(&line);
            button.set_sensitive(can_start);
        }
    );
    form.limit.connect_selected_notify(glib::clone!(
        #[weak(rename_to = number)]
        form.number,
        move |row| {
            if row.selected() == CUSTOM {
                // The list gives the focus back to its row when it closes, right after this.
                glib::idle_add_local_once(move || {
                    number.grab_focus();
                });
            }
        }
    ));

    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .child(&form.page())
        .build();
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
        .title(tr("Play"))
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
            let Some(setup) = form.setup() else { return };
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
            limit: None,
            gray_out: true,
            famous: true,
            year: None,
        }
    }

    #[test]
    fn a_limit_is_a_whole_number_above_zero() {
        assert_eq!(["10", " 25 ", "99999"].map(parse_limit), [Some(10), Some(25), Some(99999)]);
        let huge = ["100000", "99999999999999999999"].map(parse_limit);
        assert_eq!(huge, [Some(99999); 2], "more than there are is all of them");
        for wrong in ["", "0", "000", "-5", "ten", "1.5"] {
            assert_eq!(parse_limit(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn the_summary_tells_how_many_questions_there_will_be() {
        let of = |limit, best| summary(&catalog(), Some(&Setup { limit, ..setup() }), best);
        assert_eq!(of(None, 0), ("4 questions".into(), true));
        assert_eq!(of(Some(3), 0), ("3 of 4 questions".into(), true));
        assert_eq!(of(Some(4), 0), ("4 questions".into(), true));
        assert_eq!(of(Some(500), 0), ("4 questions".into(), true));
        assert_eq!(of(None, 2), ("4 questions · Best: 2".into(), true));
        let one =
            Setup { topics: vec![Topic::Capital], continents: vec![Continent::Europe], ..setup() };
        assert_eq!(summary(&catalog(), Some(&one), 0), ("1 question".into(), true));
    }

    #[test]
    fn the_summary_counts_natural_places() {
        let of = |topics: &[Topic], famous| {
            let continents = vec![Continent::Africa];
            let setup = Setup { topics: topics.to_vec(), continents, famous, ..setup() };
            summary(&catalog(), Some(&setup), 0).0
        };
        let lakes = Topic::Nature(Group::Lakes);
        assert_eq!(of(&[lakes], true), "1 question");
        assert_eq!(of(&[lakes], false), "2 questions");
        assert_eq!(of(&[lakes, Topic::Location], false), "4 questions");
    }

    #[test]
    fn the_summary_tells_what_is_missing() {
        let of = |setup: Option<Setup>| summary(&catalog(), setup.as_ref(), 9);
        let no = |text: &str| (text.to_string(), false);
        assert_eq!(of(None), no("Enter a number of questions"));
        let nothing = Setup { topics: vec![], continents: vec![], ..setup() };
        assert_eq!(of(Some(nothing)), no("Choose what to guess"));
        let nowhere = Setup { continents: vec![], ..setup() };
        assert_eq!(of(Some(nowhere)), no("Choose where to play"));
        let empty = Setup { continents: vec![Continent::Antarctica], ..setup() };
        assert_eq!(of(Some(empty)), no("There is nothing to ask here"));
    }

    #[test]
    fn a_saved_limit_is_a_choice_or_a_number() {
        assert_eq!(limit_row(None), 0);
        assert_eq!([10, 20, 50, 100].map(|n| limit_row(Some(n))), [1, 2, 3, 4]);
        assert_eq!(limit_row(Some(25)), CUSTOM);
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
        vec![Known { continents: vec![], capital, flag: false }; count]
    }

    #[test]
    fn the_summary_counts_old_states() {
        let catalog = Catalog::of_year(1279, &states(121, false));
        let nothing = Setup { topics: vec![], continents: vec![], ..setup() };
        for topics in [vec![], vec![Topic::Flag], vec![Topic::Capital, Topic::Location]] {
            let old = Setup { year: Some(1279), topics, ..nothing.clone() };
            assert_eq!(summary(&catalog, Some(&old), 0), ("121 questions".into(), true));
        }
        let modern = Setup { year: Some(1914), ..nothing };
        assert_eq!(summary(&catalog, Some(&modern), 0), ("Choose where to play".into(), false));
    }

    #[test]
    fn what_an_old_map_does_not_have_has_to_be_replaced() {
        let catalog = Catalog::of_year(1279, &states(121, true));
        let of = |topics| {
            let old = Setup { year: Some(1279), topics, ..setup() };
            summary(&catalog, Some(&old), 0)
        };
        assert_eq!(of(vec![Topic::Flag]), ("Choose what to guess".into(), false));
        assert_eq!(of(vec![Topic::Flag, Topic::Capital]), ("121 questions".into(), true));
        assert_eq!(of(Topic::COUNTRIES.to_vec()), ("242 questions".into(), true));
    }
}
