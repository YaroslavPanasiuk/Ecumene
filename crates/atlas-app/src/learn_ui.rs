//! The games beside the map in Learn.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use atlas_core::continents::Continent;
use atlas_core::lists::CountryList;
use atlas_core::progress::Progress;
use atlas_core::ready::Ready;
use atlas_core::setup::{Pick, Setup, Topic};
use atlas_core::timing::Score;
use gtk::{gio, glib};

use crate::country_row::checked_text;
use crate::game_menu::{continent_name, pick_name, rules, topic_name};
use crate::game_ui::score_text;
use crate::hover::year;
use crate::i18n::{tr, trf};
use crate::layers_ui::list_name;
use crate::played;
use crate::settings;
use crate::store::Catalogs;

/// What can be done from here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Ready(Ready),
    /// The same as an earlier game.
    Again(Setup),
    /// Asks for everything, beginning with an earlier game.
    Edit(Setup),
    /// No longer offers an earlier game.
    Remove(Setup),
    /// Asks for everything.
    Custom,
}

/// Which earlier games are there at first.
const FEW: usize = 5;

fn title(ready: Ready) -> String {
    match ready {
        // Translators: starts a game that asks what the player got wrong before.
        Ready::Mistakes => tr("Practise Mistakes"),
        // Translators: a game about where the countries are.
        Ready::World => tr("Countries of the World"),
        // Translators: a game about the flags of all countries.
        Ready::Flags => tr("Flags"),
        // Translators: a game about the capitals of all countries.
        Ready::Capitals => tr("Capitals"),
    }
}

/// The icon of games about something.
pub fn icon_of(topic: Topic) -> &'static str {
    match topic {
        Topic::Location => "ecumene-pin-symbolic",
        Topic::Flag => "ecumene-flag-symbolic",
        Topic::Capital => "ecumene-star-symbolic",
        Topic::Nature(_) => "ecumene-mountain-symbolic",
        Topic::Subdivision => "ecumene-subdivisions-symbolic",
    }
}

/// Sums a game up in two lines, such as "Flag · Europe" and "UN Members · 3 lives". Different games never have
/// the same ones.
fn describe(catalogs: &Catalogs, setup: &Setup) -> (String, String) {
    let setup = &catalogs.of(setup).effective(setup);
    let playable = catalogs.playable();
    let topics: Vec<String> = setup.topics.iter().map(|topic| topic_name(*topic)).collect();
    let mut what = vec![topics.join(", ")];
    what.extend(setup.year.map(year));
    if let Some(country) = &setup.country {
        let known = playable.iter().find(|(playable, _)| playable.key == *country);
        what.push(known.map_or(country.clone(), |(_, name)| name.to_string()));
    } else if setup.has_continents() {
        let is_world = setup.continents.len() == Continent::offered(setup.has_units()).len();
        let names = setup.continents.iter().map(|c| continent_name(*c)).collect::<Vec<_>>();
        what.push(if is_world { tr("World") } else { names.join(", ") });
    }
    let mut how = vec![];
    if setup.has_units() {
        how.extend(checked_text(setup, &playable));
    }
    if setup.year.is_none() && setup.has_countries() && setup.list != CountryList::Iso {
        how.push(list_name(setup.list));
    }
    if !setup.famous && setup.topics.iter().any(|topic| topic.group().is_some()) {
        // Translators: a game that does not only ask about famous natural places.
        how.push(tr("Also less known places"));
    }
    if setup.pick != Pick::Random {
        how.push(pick_name(setup.pick));
    }
    how.extend(rules(setup));
    (what.join(" · "), how.join(" · "))
}

/// A game with its icon and, at the end, a short note such as the best score.
struct Row {
    root: adw::ActionRow,
    note: gtk::Label,
}

impl Row {
    fn new(title: &str, icon: &str) -> Self {
        let root = adw::ActionRow::builder().activatable(true).use_markup(false).build();
        root.set_title(title);
        root.add_prefix(&gtk::Image::from_icon_name(icon));
        let note = gtk::Label::builder().css_classes(["dimmed", "numeric", "caption"]).build();
        root.add_suffix(&note);
        Self { root, note }
    }

    fn set_best(&self, best: Score) {
        let score = if best.points > 0 { score_text(best) } else { String::new() };
        self.note.set_label(&score);
        self.note.set_visible(!score.is_empty());
        let spoken = trf("Best: {}", &[&score]);
        self.note.set_tooltip_text(Some(&spoken));
        self.note.update_property(&[gtk::accessible::Property::Label(&spoken)]);
    }
}

/// An earlier game with everything that its row shows.
#[derive(Clone, PartialEq)]
struct Entry {
    setup: Setup,
    icon: &'static str,
    text: (String, String),
    best: Score,
}

pub struct Games {
    pub root: gtk::ScrolledWindow,
    /// Only there where the games cover the map.
    pub close: gtk::Button,
    ready: Vec<(Ready, Row)>,
    /// Hidden while there are no mistakes, as its frame would be seen.
    mistakes: adw::PreferencesGroup,
    /// Earlier games.
    played: adw::PreferencesGroup,
    /// What `played` shows, or could if it was unfolded.
    entries: RefCell<Vec<Entry>>,
    rows: RefCell<Vec<adw::ActionRow>>,
    /// Unfolds `played`.
    more: adw::ActionRow,
    is_unfolded: Cell<bool>,
    custom: adw::ActionRow,
    chosen: Rc<dyn Fn(Choice)>,
}

impl Games {
    pub fn new(chosen: impl Fn(Choice) + 'static) -> Rc<Self> {
        let chosen: Rc<dyn Fn(Choice)> = Rc::new(chosen);
        let close = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text(tr("Close"))
            .visible(false)
            .css_classes(["flat", "circular"])
            .build();
        // Translators: heading for the games that can be played.
        let heading = gtk::Label::builder()
            .label(tr("Games"))
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["title-2"])
            .build();
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        top.append(&heading);
        top.append(&close);
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .margin_top(18)
            .margin_bottom(18)
            .margin_start(12)
            .margin_end(12)
            .css_classes(["games"])
            .build();
        content.append(&top);
        let ready = Ready::ALL.map(|ready| {
            let icon = match ready {
                Ready::Mistakes => "view-refresh-symbolic",
                _ => icon_of(ready.setup().topics[0]),
            };
            let row = Row::new(&title(ready), icon);
            let chosen = chosen.clone();
            row.root.connect_activated(move |_| chosen(Choice::Ready(ready)));
            (ready, row)
        });
        let mistakes = adw::PreferencesGroup::new();
        let always = adw::PreferencesGroup::new();
        for (ready, row) in &ready {
            let group = if *ready == Ready::Mistakes { &mistakes } else { &always };
            group.add(&row.root);
        }
        // Translators: heading for games that were played, to play them again.
        let played =
            adw::PreferencesGroup::builder().title(tr("Played Before")).visible(false).build();
        let more = adw::ActionRow::builder().activatable(true).use_markup(false).build();
        // Translators: opens a window with all choices for a game.
        let custom = adw::ActionRow::builder().title(tr("Custom Game…")).activatable(true).build();
        custom.add_prefix(&gtk::Image::from_icon_name("list-add-symbolic"));
        let choose = chosen.clone();
        custom.connect_activated(move |_| choose(Choice::Custom));
        let own = adw::PreferencesGroup::new();
        own.add(&custom);
        [&mistakes, &always, &played, &own].into_iter().for_each(|group| content.append(group));
        let root = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .sensitive(false)
            .child(&content)
            .build();
        let this = Rc::new(Self {
            root,
            close,
            ready: ready.into(),
            mistakes,
            played,
            entries: Default::default(),
            rows: Default::default(),
            more,
            is_unfolded: Default::default(),
            custom,
            chosen,
        });
        this.more.connect_activated(glib::clone!(
            #[weak]
            this,
            move |_| {
                this.is_unfolded.set(true);
                this.show_entries();
                this.focus_entry(FEW);
            }
        ));
        this
    }

    /// Shows what there is to play, now that something was played or another world is there.
    pub fn update(&self, catalogs: &Catalogs, settings: &gio::Settings, progress: &Progress) {
        let best = |setup: &Setup| {
            let key = catalogs.key(setup);
            key.map_or_else(Score::default, |key| settings::best(settings, &key))
        };
        for (ready, row) in &self.ready {
            if *ready != Ready::Mistakes {
                row.set_best(best(&ready.setup()));
                continue;
            }
            let count = catalogs.of(&ready.setup()).asked(&ready.setup(), progress).len();
            row.note.set_label(&match count {
                1 => tr("1 question"),
                _ => trf("{} questions", &[&count.to_string()]),
            });
            row.root.set_visible(count > 0);
            self.mistakes.set_visible(count > 0);
        }
        let shown = played::shown(&settings::played(settings), catalogs, progress);
        let icon = |setup: &Setup| {
            let asked = catalogs.of(setup).effective(setup);
            asked.topics.first().map_or("", |topic| icon_of(*topic))
        };
        let entries = shown.into_iter().map(|setup| Entry {
            icon: icon(&setup),
            text: describe(catalogs, &setup),
            best: best(&setup),
            setup,
        });
        let entries: Vec<Entry> = entries.collect();
        // New rows would lose the focus.
        if *self.entries.borrow() != entries {
            self.entries.replace(entries);
            self.show_entries();
        }
    }

    fn show_entries(&self) {
        let entries = self.entries.borrow();
        for row in self.rows.take() {
            self.played.remove(&row);
        }
        if self.more.parent().is_some() {
            self.played.remove(&self.more);
        }
        let is_unfolded = self.is_unfolded.get() || entries.len() <= FEW;
        let count = if is_unfolded { entries.len() } else { FEW };
        let rows = entries.iter().take(count).map(|entry| self.entry_row(entry));
        let rows: Vec<adw::ActionRow> = rows.collect();
        rows.iter().for_each(|row| self.played.add(row));
        // Translators: shows all games that were played. {} is their number.
        self.more.set_title(&trf("Show All ({})", &[&entries.len().to_string()]));
        self.more.set_visible(!is_unfolded);
        self.played.add(&self.more);
        self.played.set_visible(!entries.is_empty());
        self.rows.replace(rows);
    }

    fn entry_row(&self, entry: &Entry) -> adw::ActionRow {
        let setup = &entry.setup;
        let row = Row::new(&entry.text.0, entry.icon);
        row.root.set_subtitle(&entry.text.1);
        row.set_best(entry.best);
        let button = |icon: &str, text: String, choice: Choice| {
            let button = gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(text)
                .valign(gtk::Align::Center)
                .css_classes(["flat", "circular"])
                .build();
            let chosen = self.chosen.clone();
            button.connect_clicked(move |_| {
                // The row of the button may go away, but not before the button is done.
                let (chosen, choice) = (chosen.clone(), choice.clone());
                glib::idle_add_local_once(move || chosen(choice));
            });
            button
        };
        let buttons = gtk::Box::builder().build();
        // Translators: opens a window with the choices of an earlier game, to change them.
        let edit = tr("Change and Play…");
        buttons.append(&button("document-edit-symbolic", edit, Choice::Edit(setup.clone())));
        // Translators: takes a game out of the list of those that were played.
        let remove = tr("Remove from List");
        buttons.append(&button("window-close-symbolic", remove, Choice::Remove(setup.clone())));
        row.root.add_suffix(&buttons);
        let (chosen, setup) = (self.chosen.clone(), setup.clone());
        row.root.connect_activated(move |_| chosen(Choice::Again(setup.clone())));
        row.root
    }

    /// Where an earlier game is in the list.
    pub fn position(&self, setup: &Setup) -> Option<usize> {
        self.entries.borrow().iter().position(|entry| entry.setup == *setup)
    }

    /// Gives the focus to an earlier game, the last one if there are fewer, or else to a new one.
    pub fn focus_entry(&self, at: usize) {
        let rows = self.rows.borrow();
        rows.get(at).or(rows.last()).unwrap_or(&self.custom).grab_focus();
    }

    /// Whether a game can start.
    pub fn set_ready(&self, is_ready: bool) {
        self.root.set_sensitive(is_ready);
    }

    /// Gives the focus to the first game.
    pub fn focus(&self) {
        if let Some((_, row)) = self.ready.iter().find(|(_, row)| row.root.get_visible()) {
            row.root.grab_focus();
        }
    }
}

#[cfg(test)]
impl Games {
    pub fn row(&self, choice: Choice) -> &adw::ActionRow {
        &self.ready.iter().find(|(ready, _)| Choice::Ready(*ready) == choice).unwrap().1.root
    }

    pub fn note(&self, choice: Choice) -> String {
        let row = self.ready.iter().find(|(ready, _)| Choice::Ready(*ready) == choice);
        row.unwrap().1.note.label().into()
    }

    pub fn entry(&self, at: usize) -> adw::ActionRow {
        self.rows.borrow()[at].clone()
    }

    pub fn more(&self) -> &adw::ActionRow {
        &self.more
    }

    pub fn has_heading(&self) -> bool {
        self.played.get_visible()
    }

    /// The earlier games as they are shown.
    pub fn entries(&self) -> Vec<String> {
        let text = |row: &adw::ActionRow| {
            let parts = [row.title().to_string(), row.subtitle().unwrap_or_default().into()];
            parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
        };
        self.rows.borrow().iter().map(text).collect()
    }
}

#[cfg(test)]
mod tests {
    use atlas_core::fixtures::playable_world;
    use atlas_core::geography::Group;

    use super::*;

    #[test]
    fn different_games_read_differently() {
        let catalogs = Catalogs::new(&playable_world(), &[]);
        let europe = Setup { continents: vec![Continent::Europe], ..Ready::Flags.setup() };
        let rivers = |famous| {
            let topics = vec![Topic::Flag, Topic::Nature(Group::Rivers)];
            Setup { topics, famous, ..europe.clone() }
        };
        let games = [
            europe.clone(),
            Setup { lives: Some(3), ..europe.clone() },
            Setup { seconds: Some(10), ..europe.clone() },
            Setup { list: CountryList::UnMembers, ..europe.clone() },
            Setup { pick: Pick::Mistakes, ..europe.clone() },
            Setup { gray_out: false, ..europe.clone() },
            rivers(true),
            rivers(false),
        ];
        let texts = games.map(|setup| describe(&catalogs, &setup));
        for (i, text) in texts.iter().enumerate() {
            assert!(!texts[..i].contains(text), "{text:?}");
        }
        assert_eq!(texts[1], ("Flag · Europe".into(), "3 lives".into()));
        let members = Setup { list: CountryList::UnMembers, lives: Some(3), ..europe };
        assert_eq!(describe(&catalogs, &members).1, "UN Members · 3 lives");
    }

    #[test]
    fn games_about_units_are_described() {
        let world = atlas_core::format::decode(&crate::store::bundled()).unwrap();
        let catalogs = Catalogs::new(&world, &[]).with_units(&crate::store::bundled_playable());
        let units = |country: Option<&str>, continents: &[Continent]| Setup {
            topics: vec![Topic::Subdivision],
            country: country.map(Into::into),
            continents: continents.to_vec(),
            ..Ready::World.setup()
        };
        let text = |setup: Setup| {
            let (what, how) = describe(&catalogs, &setup);
            [what, how]
        };
        let is_checked = |key: &str| {
            catalogs.playable().into_iter().find(|(c, _)| c.key == key).unwrap().0.is_checked
        };
        assert!(is_checked("UKR") && !is_checked("JPN"));
        assert_eq!(text(units(Some("UKR"), &[])), ["Subdivisions · Ukraine", ""]);
        let japan = Setup { seconds: Some(10), ..units(Some("JPN"), &[]) };
        let expected = ["Subdivisions · Japan", "Not fully checked · 10 seconds"];
        assert_eq!(text(japan), expected);
        let countries = catalogs.playable();
        let europe = units(None, &[Continent::Europe]);
        let checked = checked_text(&europe, &countries).unwrap();
        // What was chosen for other games says nothing.
        let (topics, year) = (vec![Topic::Flag, Topic::Subdivision], Some(1914));
        let lives = Setup { lives: Some(3), topics, year, ..europe };
        let expected = ["Subdivisions · Europe", &format!("{checked} · 3 lives")];
        assert_eq!(text(lives), expected);
        for world in [&Continent::ALL[..], Continent::offered(true)] {
            assert_eq!(text(units(None, world))[0], "Subdivisions · World");
        }
    }
}
