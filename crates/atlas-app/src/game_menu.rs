//! The menu that sets up a game.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use atlas_core::continents::Continent;
use atlas_core::geography::Group;
use atlas_core::lists::CountryList;
use atlas_core::setup::{Catalog, Setup, Topic};
use gtk::{gio, glib};

use crate::advanced::list_name;
use crate::i18n::{tr, trf};
use crate::settings;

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

/// How many questions the game will have or what is missing, and whether it can start. Without a setup, the
/// number of questions makes no sense.
fn summary(catalog: &Catalog, setup: Option<&Setup>, best: u32) -> (String, bool) {
    let missing = |text: String| (text, false);
    let Some(setup) = setup else { return missing(tr("Enter a number of questions")) };
    if setup.topics.is_empty() {
        return missing(tr("Choose what to guess"));
    }
    if setup.continents.is_empty() {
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

fn section(title: String, parts: &[&gtk::Widget]) -> gtk::Box {
    let section = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let heading = gtk::Label::builder().label(title).xalign(0.0).css_classes(["heading"]).build();
    section.append(&heading);
    parts.iter().for_each(|part| section.append(*part));
    section
}

/// The widgets that hold the choices.
struct Form {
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
    fn new(last: &Setup) -> Self {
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
        Self {
            topics: Topic::COUNTRIES.map(topic),
            nature: Group::ALL.map(|group| topic(Topic::Nature(group))),
            which_frame: rows(&[which.upcast_ref()]),
            which,
            list_frame: rows(&[list.upcast_ref()]),
            list,
            // Translators: all continents.
            world: choice(tr("World"), Continent::ALL.iter().all(|c| last.continents.contains(c))),
            continents: Continent::ALL.map(|c| (c, choice(name(c), last.continents.contains(&c)))),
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
        let topics = choices(self.topics.iter().map(|(_, button)| button));
        let nature = choices(self.nature.iter().map(|(_, button)| button));
        let continents = self.continents.iter().map(|(_, button)| button);
        let places = choices(std::iter::once(&self.world).chain(continents));
        let game =
            rows(&[self.limit.upcast_ref(), self.number.upcast_ref(), self.gray_out.upcast_ref()]);
        page.append(&section(
            tr("Countries"),
            &[topics.upcast_ref(), self.list_frame.upcast_ref()],
        ));
        // Translators: heading for the choice of seas, rivers, mountains and so on.
        page.append(&section(tr("Nature"), &[nature.upcast_ref(), self.which_frame.upcast_ref()]));
        // Translators: heading for the choice of continents.
        page.append(&section(tr("Where"), &[places.upcast_ref()]));
        // Translators: heading for the rules of a game.
        page.append(&section(tr("Game"), &[game.upcast_ref()]));
        page
    }

    /// What is chosen, or nothing if the number of questions makes no sense.
    fn setup(&self) -> Option<Setup> {
        fn on<T: Copy>(choices: &[(T, gtk::ToggleButton)]) -> Vec<T> {
            choices.iter().filter(|(_, button)| button.is_active()).map(|(t, _)| *t).collect()
        }
        let limit = match self.limit.selected() {
            0 => None,
            CUSTOM => Some(parse_limit(&self.number.text())?),
            row => LIMITS.get(row as usize - 1).copied(),
        };
        Some(Setup {
            topics: [on(&self.topics), on(&self.nature)].concat(),
            list: CountryList::ALL.get(self.list.selected() as usize).copied().unwrap_or_default(),
            continents: on(&self.continents),
            limit,
            gray_out: self.gray_out.is_active(),
            famous: self.which.selected() == 0,
            year: None,
        })
    }

    /// Shows only the choices that matter.
    fn tidy(&self) {
        let is_any = |choices: &[(Topic, gtk::ToggleButton)]| {
            choices.iter().any(|(_, button)| button.is_active())
        };
        self.list_frame.set_visible(is_any(&self.topics));
        self.which_frame.set_visible(is_any(&self.nature));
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
        for row in [&self.list, &self.which, &self.limit] {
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
    catalog: Catalog,
    settings: &gio::Settings,
    start: impl Fn(Setup) + 'static,
) {
    let form = Rc::new(Form::new(&settings::game(settings)));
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
            form.tidy();
            let setup = form.setup();
            let best = setup.as_ref().map_or(0, |s| settings::best(&settings, &catalog.key(s)));
            let (line, can_start) = summary(&catalog, setup.as_ref(), best);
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
}
