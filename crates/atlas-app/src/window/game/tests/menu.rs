//! Choosing a game in the menu.

use atlas_core::continents::Continent;

use super::*;

/// Opens the menu, beginning with the last game, and waits until it can ask about units.
fn open_menu(w: &Rc<Window>) -> adw::Dialog {
    w.choose_game();
    menu(w)
}

fn menu(w: &Window) -> adw::Dialog {
    let s = Duration::from_secs;
    let is_there = || w.window.visible_dialog().is_some_and(|dialog| dialog.is_mapped());
    assert!(wait(is_there, s(20)), "the menu opens");
    let dialog = w.window.visible_dialog().unwrap();
    assert!(wait(|| units_toggle(&dialog).is_enabled(), s(20)), "the units are counted");
    dialog
}

pub(super) fn all<T: IsA<gtk::Widget>>(of: &gtk::Widget) -> Vec<T> {
    let children = std::iter::successors(of.first_child(), |child| child.next_sibling());
    let found = of.downcast_ref().cloned().into_iter();
    found.chain(children.flat_map(|child| all(&child))).collect()
}

/// Chooses what the game is about.
fn kinds(dialog: &adw::Dialog) -> adw::ToggleGroup {
    find(dialog.upcast_ref()).expect("there is a choice of what the game is about")
}

fn units_toggle(dialog: &adw::Dialog) -> adw::Toggle {
    kinds(dialog).toggle_by_name("subdivisions").unwrap()
}

fn choose_kind(dialog: &adw::Dialog, label: &str) {
    let buttons = all::<gtk::ToggleButton>(kinds(dialog).upcast_ref());
    let button = buttons.into_iter().find(|b| name_of(b) == label);
    button.expect(label).emit_clicked();
}

/// What a button says, also if it is hidden.
fn name_of(button: &gtk::ToggleButton) -> String {
    find::<gtk::Label>(button.upcast_ref()).unwrap().label().into()
}

/// One of the choices that can be ticked, if it is there.
fn tick(dialog: &adw::Dialog, label: &str) -> Option<gtk::ToggleButton> {
    let mut buttons = all::<gtk::ToggleButton>(dialog.upcast_ref()).into_iter();
    buttons.find(|b| b.has_css_class("choice") && name_of(b) == label)
}

/// The names of the choices that are ticked and can be seen.
fn ticked(dialog: &adw::Dialog) -> Vec<String> {
    let buttons = all::<gtk::ToggleButton>(dialog.upcast_ref()).into_iter();
    let ticked = buttons.filter(|b| b.has_css_class("choice") && b.is_active() && b.is_mapped());
    ticked.map(|b| name_of(&b)).collect()
}

fn country_row(dialog: &adw::Dialog) -> adw::ComboRow {
    titled(dialog.upcast_ref(), "Country").unwrap()
}

fn chosen_name(row: &adw::ComboRow) -> String {
    row.selected_item().and_downcast::<gtk::StringObject>().unwrap().string().into()
}

fn select(row: &adw::ComboRow, name: &str) {
    let names = row.model().unwrap();
    let name_at = |i| names.item(i).and_downcast::<gtk::StringObject>().unwrap().string();
    row.set_selected((0..names.n_items()).find(|i| name_at(*i) == name).expect(name));
}

/// Says how many questions there are.
fn count_text(dialog: &adw::Dialog) -> String {
    let labels = all::<gtk::Label>(dialog.upcast_ref()).into_iter();
    let mut counts = labels.filter(|label| label.has_css_class("numeric") && label.is_mapped());
    counts.next().unwrap().label().into()
}

fn with_text(dialog: &adw::Dialog, text: &str) -> Option<gtk::Button> {
    let mut buttons = all::<gtk::Button>(dialog.upcast_ref()).into_iter();
    buttons.find(|button| button.label().as_deref() == Some(text) && button.is_mapped())
}

fn settle() {
    wait(|| false, Duration::from_millis(400));
}

#[gtk::test]
#[ignore = "needs a display"]
fn a_game_about_one_country_is_chosen() {
    let s = Duration::from_secs;
    let w = open_learn("ChooseCountry");
    let dialog = open_menu(&w);
    choose_kind(&dialog, "Subdivisions");
    settle();
    let continents =
        ["Africa", "Asia", "Europe", "North America", "Oceania", "South America"].map(String::from);
    assert_eq!(ticked(&dialog)[0], "World");
    assert_eq!(ticked(&dialog)[1..], continents);
    let row = country_row(&dialog);
    assert!(!row.is_mapped());
    tick(&dialog, "One Country").unwrap().emit_clicked();
    settle();
    assert_eq!(ticked(&dialog), ["One Country"]);
    assert!(row.is_mapped());
    select(&row, "Japan");
    assert_eq!(count_text(&dialog), "47 questions");
    with_text(&dialog, "_Start").unwrap().emit_clicked();
    assert!(wait(|| w.is_asking(), s(20)), "the game starts");
    assert_eq!(shown_atlas(&w).countries.as_ref().unwrap().keys, ["JPN"]);
    w.leave_game();
    assert!(wait(|| has_games(&w) && w.games.root.is_sensitive(), s(20)));
    assert_eq!(w.games.entries(), ["Subdivisions · Japan · Not fully checked"]);

    // The menu begins with it, also from there.
    let played = settings::played(&w.learner().settings)[0].clone();
    for is_edited in [false, true] {
        match is_edited {
            true => w.play(Choice::Edit(played.clone())),
            false => w.choose_game(),
        }
        let dialog = menu(&w);
        settle();
        assert_eq!(kinds(&dialog).active_name().as_deref(), Some("subdivisions"));
        assert_eq!(ticked(&dialog), ["One Country"]);
        assert_eq!(chosen_name(&country_row(&dialog)), "Japan");
        assert_eq!(count_text(&dialog), "47 questions");
        dialog.force_close();
        assert!(wait(|| w.window.visible_dialog().is_none(), s(5)));
    }
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn one_country_and_continents_exclude_each_other() {
    let w = open_learn("Exclude");
    let dialog = open_menu(&w);
    let press = |label: &str| {
        tick(&dialog, label).unwrap().emit_clicked();
        settle();
        ticked(&dialog)
    };
    choose_kind(&dialog, "Subdivisions");
    press("World");
    assert_eq!(count_text(&dialog), "Choose where to play");
    press("Asia");
    assert_eq!(press("Europe"), ["Asia", "Europe"]);
    assert_eq!(press("One Country"), ["One Country"]);
    assert_eq!(press("Africa"), ["Africa"]);
    press("One Country");
    assert_eq!(press("World").len(), 7);
    assert_eq!(press("One Country"), ["One Country"]);

    // A game about countries takes place where it did before.
    choose_kind(&dialog, "Countries");
    settle();
    assert!(
        !country_row(&dialog).is_mapped() && !tick(&dialog, "One Country").unwrap().is_mapped()
    );
    let world = ticked(&dialog);
    assert!(world.contains(&"World".into()) && world.contains(&"Antarctica".into()), "{world:?}");
    choose_kind(&dialog, "Subdivisions");
    settle();
    assert_eq!(ticked(&dialog), ["One Country"]);

    // What is ticked there does not change the kind of place here.
    for label in ["Europe", "World"] {
        choose_kind(&dialog, "Countries");
        settle();
        press(label);
        press(label);
        choose_kind(&dialog, "Subdivisions");
        settle();
        assert_eq!(ticked(&dialog), ["One Country"], "after {label}");
    }
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn choices_come_back() {
    let s = Duration::from_secs;
    let w = open_learn("ChoicesBack");
    let dialog = open_menu(&w);
    let map = |dialog: &adw::Dialog| titled::<adw::ComboRow>(dialog.upcast_ref(), "Map").unwrap();
    let (years, row) = (shown_atlas(&w).catalogs.years(), map(&dialog));
    let year_row = |year| years.iter().position(|y| *y == year).unwrap() as u32 + 1;
    row.set_selected(year_row(1914));
    tick(&dialog, "Flag").unwrap().emit_clicked();
    settle();
    let before = (ticked(&dialog), count_text(&dialog));
    assert!(before.0.contains(&"Flag".into()) && before.0.contains(&"World".into()));
    choose_kind(&dialog, "Subdivisions");
    settle();
    assert!(!row.is_mapped() && !tick(&dialog, "Flag").unwrap().is_mapped());
    assert_ne!(count_text(&dialog), before.1);
    choose_kind(&dialog, "Countries");
    settle();
    assert_eq!((ticked(&dialog), count_text(&dialog)), before);
    assert_eq!(row.selected(), year_row(1914));

    // A map on which there is only one thing to ask.
    row.set_selected(year_row(1279));
    tick(&dialog, "Location").unwrap();
    settle();
    choose_kind(&dialog, "Subdivisions");
    choose_kind(&dialog, "Countries");
    row.set_selected(year_row(1914));
    settle();
    assert_eq!(ticked(&dialog), before.0);

    // They are there in the next menu too, and mean nothing to the game.
    choose_kind(&dialog, "Subdivisions");
    tick(&dialog, "One Country").unwrap().emit_clicked();
    select(&country_row(&dialog), "Slovenia");
    with_text(&dialog, "_Start").unwrap().emit_clicked();
    assert!(wait(|| w.is_asking(), s(20)), "the game starts");
    assert_eq!(shown_atlas(&w).year(), None);
    w.leave_game();
    assert!(wait(|| has_games(&w) && w.games.root.is_sensitive(), s(20)));
    assert_eq!(w.games.entries(), ["Subdivisions · Slovenia · Not fully checked"]);
    let dialog = open_menu(&w);
    choose_kind(&dialog, "Countries");
    settle();
    assert_eq!(ticked(&dialog), before.0);
    assert_eq!(map(&dialog).selected(), year_row(1914));

    // World means what is offered, so Antarctica stays as it was.
    for stays in [true, false] {
        let press = |label: &str| tick(&dialog, label).unwrap().emit_clicked();
        if tick(&dialog, "Antarctica").unwrap().is_active() != stays {
            press("Antarctica");
        }
        choose_kind(&dialog, "Subdivisions");
        if !tick(&dialog, "One Country").unwrap().is_active() {
            press("One Country");
        }
        ["World"; 3].into_iter().for_each(press); // On, off and on again.
        choose_kind(&dialog, "Countries");
        settle();
        let ticked = ticked(&dialog);
        assert_eq!(ticked.contains(&"Antarctica".into()), stays, "{ticked:?}");
        assert_eq!(ticked.contains(&"World".into()), stays, "{ticked:?}");
    }
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn countries_and_nature_are_asked_apart() {
    let s = Duration::from_secs;
    let w = open_learn("NatureTab");
    let dialog = open_menu(&w);
    let press = |dialog: &adw::Dialog, label: &str| {
        tick(dialog, label).unwrap().emit_clicked();
        settle();
    };
    let map = |dialog: &adw::Dialog| titled::<adw::ComboRow>(dialog.upcast_ref(), "Map").unwrap();
    let is_seen = |dialog: &adw::Dialog, label: &str| tick(dialog, label).unwrap().is_mapped();
    press(&dialog, "Flag");
    map(&dialog).set_selected(1);
    settle();
    assert!(is_seen(&dialog, "Location") && !is_seen(&dialog, "Lakes"));

    choose_kind(&dialog, "Nature");
    settle();
    assert!(is_seen(&dialog, "Lakes") && !is_seen(&dialog, "Location"));
    assert!(is_seen(&dialog, "World") && !is_seen(&dialog, "One Country"));
    assert!(!map(&dialog).is_mapped());
    assert_eq!(count_text(&dialog), "Choose what to guess");
    press(&dialog, "Lakes");
    with_text(&dialog, "_Start").unwrap().emit_clicked();
    assert!(wait(|| w.is_asking(), s(20)), "the game starts");
    assert_eq!(shown_atlas(&w).year(), None);
    w.leave_game();
    assert!(wait(|| has_games(&w) && w.games.root.is_sensitive(), s(20)));
    assert_eq!(w.games.entries(), ["Lakes · World"]);

    // The next menu opens the same tab, and the other one is as it was left.
    let dialog = open_menu(&w);
    settle();
    assert_eq!(kinds(&dialog).active_name().as_deref(), Some("nature"));
    assert!(ticked(&dialog).contains(&"Lakes".into()));
    choose_kind(&dialog, "Countries");
    settle();
    assert_eq!(map(&dialog).selected(), 1);
    map(&dialog).set_selected(0);
    settle();
    let countries = ticked(&dialog);
    assert!(countries.contains(&"Location".into()) && countries.contains(&"Flag".into()));
    dialog.force_close();
    assert!(wait(|| w.window.visible_dialog().is_none(), s(5)));

    // A game from before that mixes both.
    let topics = vec![Topic::Capital, Topic::Nature(atlas_core::geography::Group::Rivers)];
    w.play(Choice::Edit(Setup { topics, ..europe() }));
    let dialog = menu(&w);
    settle();
    assert_eq!(ticked(&dialog), ["Capital", "Europe"]);
    choose_kind(&dialog, "Nature");
    settle();
    assert_eq!(ticked(&dialog), ["Rivers", "Europe"]);
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn only_fifty_are_asked() {
    let w = open_learn("Fifty");
    let dialog = open_menu(&w);
    const OFFER: &str = "Ask only 50";
    assert!(with_text(&dialog, OFFER).is_none(), "{}", count_text(&dialog));
    choose_kind(&dialog, "Subdivisions");
    settle();
    let world = Setup { continents: Continent::ALL.to_vec(), ..units_in(Continent::Asia) };
    let catalogs = w.catalogs(&shown_atlas(&w));
    let count = catalogs.of(&world).available(&world);
    assert!(count > 3000, "{count}");
    assert_eq!(count_text(&dialog), format!("{count} questions"));
    with_text(&dialog, OFFER).unwrap().emit_clicked();
    settle();
    assert_eq!(count_text(&dialog), format!("50 of {count} questions"));
    assert!(with_text(&dialog, OFFER).is_none());
    let focus = gtk::prelude::GtkWindowExt::focus(&w.window);
    assert_eq!(focus, Some(with_text(&dialog, "_Start").unwrap().upcast()));
    let limit: adw::ComboRow = titled(dialog.upcast_ref(), "Number of Questions").unwrap();
    assert_eq!(limit.selected(), 3);
    limit.set_selected(0);
    assert!(with_text(&dialog, OFFER).is_some());
    tick(&dialog, "One Country").unwrap().emit_clicked();
    select(&country_row(&dialog), "Japan");
    settle();
    assert!(with_text(&dialog, OFFER).is_none(), "there are few");
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn the_menu_gets_the_units_when_they_are_counted() {
    let w = open_learn("LateUnits");
    let map = Arc::downgrade(&shown_atlas(&w));
    let holders = map.strong_count();
    w.choose_game();
    assert_eq!(map.strong_count(), holders, "the menu needs only its catalogs");
    let dialog = w.window.visible_dialog().expect("it does not wait for a usual game");
    assert!(!units_toggle(&dialog).is_enabled());
    tick(&dialog, "Capital").unwrap().emit_clicked();
    tick(&dialog, "Asia").unwrap().emit_clicked();
    let dialog = menu(&w);
    settle();
    let chosen = ticked(&dialog);
    assert!(chosen.contains(&"Capital".into()) && !chosen.contains(&"Asia".into()));
    assert!(chosen.contains(&"Europe".into()));
    assert_eq!(units_toggle(&dialog).tooltip(), "");
    choose_kind(&dialog, "Subdivisions");
    settle();
    assert!(count_text(&dialog).ends_with(" questions"), "{}", count_text(&dialog));
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn the_menu_waits_for_the_last_game_about_units() {
    let w = open_learn("WaitForUnits");
    settings::set_game(&w.learner().settings, &units_of("UKR"));
    w.choose_game();
    w.choose_game();
    assert!(w.window.visible_dialog().is_none());
    let dialog = menu(&w);
    settle();
    assert_eq!(kinds(&dialog).active_name().as_deref(), Some("subdivisions"));
    assert_eq!(chosen_name(&country_row(&dialog)), "Ukraine");
    dialog.force_close();
    settle();
    assert!(w.window.visible_dialog().is_none(), "there was only one");
    w.window.destroy();
}

/// Waits until the units are counted, and a little longer.
fn count(w: &Window) {
    assert!(wait(|| w.counted.get().is_some(), Duration::from_secs(20)), "they are counted");
    settle();
}

#[gtk::test]
#[ignore = "needs a display"]
fn a_late_menu_does_not_open_over_a_game() {
    let w = open_learn("LateMenuGame");
    settings::set_game(&w.learner().settings, &units_of("UKR"));
    w.choose_game();
    w.play_setup(europe(), false);
    assert!(w.is_playing(), "its map is there already");
    count(&w);
    assert!(w.window.visible_dialog().is_none());
    w.leave_game();

    // Counted by now, so it opens at once.
    w.choose_game();
    assert!(w.window.visible_dialog().is_some());
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn a_late_menu_does_not_open_over_a_game_that_loads() {
    let w = open_learn("LateMenuLoad");
    settings::set_game(&w.learner().settings, &units_of("UKR"));
    w.choose_game();
    w.play_setup(units_of("JPN"), false);
    assert!(!w.is_playing(), "its map is still to be loaded");
    count(&w);
    assert!(wait(|| w.is_asking(), Duration::from_secs(20)), "the game starts");
    settle();
    assert!(w.window.visible_dialog().is_none());
    w.leave_game();
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn a_late_menu_does_not_open_outside_learn() {
    let w = open_learn("LateMenuExplore");
    settings::set_game(&w.learner().settings, &units_of("UKR"));
    w.choose_game();
    explore(&w, false);
    count(&w);
    assert!(w.window.visible_dialog().is_none());
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn a_country_is_searched_for() {
    let s = Duration::from_secs;
    let w = open_learn("SearchCountry");
    let dialog = open_menu(&w);
    choose_kind(&dialog, "Subdivisions");
    tick(&dialog, "One Country").unwrap().emit_clicked();
    settle();
    let row = country_row(&dialog);
    ActionRowExt::activate(&row);
    let popover: gtk::Popover = find(row.upcast_ref()).unwrap();
    let list: gtk::ListView = find(popover.upcast_ref()).unwrap();
    assert!(wait(|| list.is_mapped(), s(5)), "the list opens");
    let search: gtk::SearchEntry = find(popover.upcast_ref()).unwrap();
    assert!(search.is_mapped());
    let names = || {
        let texts = shown_in(list.upcast_ref()).1;
        texts.chunks(2).map(|line| line[0].clone()).collect::<Vec<_>>()
    };
    search.set_text("pana");
    assert!(wait(|| names() == ["Panama"], s(5)), "{:?}", names());
    search.delete_text(3, 4); // So that the line of Japan is made anew, as the first one.
    assert!(wait(|| names() == ["Japan", "Panama"], s(5)), "{:?}", names());
    assert_eq!(shown_in(list.upcast_ref()).1[1], "47 subdivisions", "its own number");
    list.model().unwrap().select_item(0, true); // As a click does.
    list.emit_by_name::<()>("activate", &[&0u32]);
    assert!(wait(|| !list.is_mapped(), s(5)), "the list closes");
    settle();
    assert_eq!(chosen_name(&row), "Japan");
    assert_eq!(count_text(&dialog), "47 questions");

    // The next time all are there, with a mark at the one that is chosen.
    ActionRowExt::activate(&row);
    assert!(wait(|| list.is_mapped(), s(5)), "the list opens");
    settle();
    let lines = || {
        let marks = all::<gtk::Image>(list.upcast_ref()).into_iter().filter(|m| m.opacity() == 1.0);
        marks.filter_map(|mark| mark.parent()).map(|line| shown_in(&line).1).collect::<Vec<_>>()
    };
    assert!(wait(|| lines() == [["Japan", "47 subdivisions"]], s(5)), "{:?}", lines());
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn the_menu_works_without_the_file() {
    let s = Duration::from_secs;
    let w = open_learn("NoUnits");
    let uncounted = || Rc::new(shown_atlas(&w).catalogs.clone());
    // The last game was about units, and about Europe before that.
    let topics = vec![Topic::Flag, Topic::Subdivision];
    let last = Setup { topics, country: Some("JPN".into()), ..europe() };
    let started = Rc::new(std::cell::RefCell::new(None));
    let start = glib::clone!(
        #[strong]
        started,
        move |setup| {
            started.replace(Some(setup));
        }
    );
    let (now, later) = (uncounted(), uncounted());
    let counted = async move { Some(later) };
    let progress = w.learner().notebook.progress().clone();
    game_menu::present(&w.window, &last, now, counted, &w.learner().settings, progress, start);
    let dialog = w.window.visible_dialog().unwrap();
    assert!(wait(|| dialog.is_mapped(), s(5)));
    settle();
    assert!(!units_toggle(&dialog).is_enabled());
    assert_eq!(units_toggle(&dialog).tooltip(), "The file of subdivisions cannot be read");
    assert_eq!(kinds(&dialog).active_name().as_deref(), Some("countries"));
    assert_eq!(ticked(&dialog), ["Flag", "Europe"]);
    with_text(&dialog, "_Start").unwrap().emit_clicked();
    let flags = Setup { topics: vec![Topic::Flag], ..europe() };
    assert_eq!(started.take(), Some(flags.clone()));
    w.start_game(flags);
    assert!(wait(|| w.is_asking(), s(20)), "the game starts");
    w.leave_game();
    w.window.destroy();
}

/// Nothing is cut off at the sides, and a game can be started without scrolling.
fn fits(w: &Window, dialog: &adw::Dialog, what: &str) {
    let (width, height) = (w.window.width() as f32, w.window.height() as f32);
    let is_read = |widget: &gtk::Widget| widget.is::<gtk::Label>() || widget.is::<gtk::Button>();
    let all = all::<gtk::Widget>(dialog.upcast_ref()).into_iter();
    for widget in all.filter(|widget| is_read(widget) && widget.is_mapped()) {
        let at = bounds(w, &widget);
        assert!(at.x() >= 0.0 && at.x() + at.width() <= width, "{what}: {widget:?} {at:?}");
        if let Some(label) = widget.downcast_ref::<gtk::Label>() {
            assert!(!label.layout().is_ellipsized(), "{what}: {}", label.label());
        }
    }
    let start = bounds(w, &with_text(dialog, "_Start").unwrap());
    assert!(start.y() + start.height() <= height, "{what}: {start:?}");
}

#[gtk::test]
#[ignore = "needs a display"]
fn the_menu_fits() {
    let w = open_learn("MenuFits");
    resize(&w, 360, 300);
    let dialog = open_menu(&w);
    settle();
    fits(&w, &dialog, "countries");
    choose_kind(&dialog, "Nature");
    settle();
    fits(&w, &dialog, "nature");
    choose_kind(&dialog, "Subdivisions");
    settle();
    assert!(with_text(&dialog, "Ask only 50").is_some());
    fits(&w, &dialog, "the world");
    tick(&dialog, "One Country").unwrap().emit_clicked();
    settle();
    let row = country_row(&dialog);
    let catalogs = w.catalogs(&shown_atlas(&w));
    for (_, name) in catalogs.playable() {
        select(&row, name);
        wait(|| false, Duration::from_millis(50));
        assert_eq!(chosen_name(&row), name);
        fits(&w, &dialog, name);
        let all = all::<gtk::Label>(row.upcast_ref()).into_iter();
        let all = all.filter(|label| label.is_mapped() && !label.label().is_empty());
        for label in all {
            let at = label.compute_bounds(&row).unwrap();
            let is_inside = at.y() >= 0.0 && at.y() + at.height() <= row.height() as f32;
            assert!(is_inside, "{name}: {} {at:?} in {}", label.label(), row.height());
            let lines = label.layout().line_count();
            assert!(label.label() != "Country" || lines == 1, "{name}");
        }
    }
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn units_are_only_listed_again_for_another_map() {
    let s = Duration::from_secs;
    let w = open_learn("KeptCatalogs");
    let catalogs = || w.catalogs(&shown_atlas(&w));
    let uncounted = catalogs();
    assert!(Rc::ptr_eq(&uncounted, &catalogs()) && !uncounted.has_units());
    w.count_units();
    assert!(wait(|| catalogs().has_units(), s(20)), "they are counted");
    let counted = catalogs();
    w.arrange();
    assert!(Rc::ptr_eq(&counted, &catalogs()));
    let first = shown_atlas(&w);
    w.settings.set_string(settings::LIST, "un-members").unwrap();
    assert!(wait(|| !Arc::ptr_eq(&first, &shown_atlas(&w)), s(20)));
    assert!(!Rc::ptr_eq(&counted, &catalogs()) && catalogs().has_units());
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn games_about_two_countries_are_told_apart() {
    let w = open_learn("TwoCountries");
    let games = [units_of("UKR"), units_of("JPN"), units_in(Continent::Oceania)];
    settings::set_played(&w.learner().settings, &games);
    w.show_layers();
    assert!(wait(|| w.games.entries().len() == 3, Duration::from_secs(20)), "counted and shown");
    let entries = w.games.entries();
    assert_eq!(
        entries[..2],
        ["Subdivisions · Ukraine", "Subdivisions · Japan · Not fully checked"]
    );
    assert!(entries[2].starts_with("Subdivisions · Oceania"), "{entries:?}");
    let icon: gtk::Image = find(w.games.entry(0).upcast_ref()).unwrap();
    assert_eq!(icon.icon_name().as_deref(), Some("ecumene-subdivisions-symbolic"));
    w.window.destroy();
}
