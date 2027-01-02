//! Several people who learn on one device.

use super::menu::all;
use super::*;
use crate::profiles;

/// Adds Taras to Olena, who has played so far. Gives the id of Taras.
fn two(w: &Rc<Window>) -> String {
    let id = profiles::add(&w.settings, Some("Olena"), "Taras").unwrap();
    w.arrange();
    id
}

/// Tests share their settings.
fn forget(w: &Window) {
    w.settings.reset("profiles");
    w.settings.reset("profile");
}

fn is_enabled(w: &Window, name: &str) -> bool {
    w.window.lookup_action(name).unwrap().is_enabled()
}

fn is_offered(w: &Window) -> bool {
    w.profile.root.is_visible()
}

#[gtk::test]
#[ignore = "needs a display"]
fn a_profile_has_its_own_progress() {
    let w = open_learn("Profiles");
    assert!(!is_offered(&w), "there is nobody else");
    settings::set_played(&w.learner().settings, &[europe()]);
    w.learner().notebook.note("find-places:FRA", false);
    let taras = two(&w);
    assert!(is_offered(&w));
    assert_eq!(w.profile.name(), "Olena");
    assert_eq!(w.games.entries(), ["Location · Europe"]);

    w.window.lookup_action("profile").unwrap().activate(Some(&taras.to_variant()));
    assert_eq!(w.profile.name(), "Taras");
    assert_eq!(w.window.lookup_action("profile").unwrap().state(), Some(taras.to_variant()));
    assert_eq!(profiles::current(&w.settings), taras, "it is remembered");
    assert_eq!(w.games.entries(), Vec::<String>::new());
    assert_eq!(*w.learner().notebook.progress(), Default::default());

    w.switch_profile("main");
    assert_eq!(w.profile.name(), "Olena");
    assert_eq!(w.games.entries(), ["Location · Europe"]);
    set_mode(&w, "explore");
    assert!(!is_offered(&w));
    forget(&w);
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn nobody_else_gets_a_score() {
    let w = open_learn("ProfileGame");
    let taras = two(&w);
    w.start_game(europe());
    assert!(wait(|| w.is_asking(), Duration::from_secs(20)), "the game starts");
    let actions = ["profile", "add-profile", "manage-profiles"];
    assert!(actions.iter().all(|name| !is_enabled(&w, name)));
    w.switch_profile(&taras);
    assert_eq!(profiles::current(&w.settings), "main");
    w.leave_game();
    assert!(actions.iter().all(|name| is_enabled(&w, name)));
    forget(&w);
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn switching_calls_off_a_loading_game() {
    let w = open_learn("ProfileLoad");
    let taras = two(&w);
    w.start_game(Setup { year: Some(1914), ..Ready::World.setup() });
    assert!(!w.games.root.is_sensitive() && !w.is_playing(), "it is loading");
    w.switch_profile(&taras);
    assert!(wait(|| w.games.root.is_sensitive(), Duration::from_secs(20)));
    wait(|| w.is_playing(), Duration::from_secs(1));
    assert!(!w.is_playing());
    assert!(w.games.entries().is_empty());
    forget(&w);
    w.window.destroy();
}

/// Presses the button of a dialog that has this style, once it can be seen.
fn press(dialog: &impl IsA<gtk::Widget>, style: &str) {
    let found = || {
        let mut buttons = all::<gtk::Button>(dialog.upcast_ref()).into_iter();
        buttons.find(|button| button.has_css_class(style) && button.is_mapped())
    };
    assert!(wait(|| found().is_some(), Duration::from_secs(5)), "the dialog opens");
    found().unwrap().emit_clicked();
}

#[gtk::test]
#[ignore = "needs a display"]
fn adding_asks_for_names() {
    let w = open_learn("ProfileAdd");
    let ask = || {
        w.window.lookup_action("add-profile").unwrap().activate(None);
        let dialog = w.window.visible_dialog().unwrap();
        dialog.downcast::<adw::AlertDialog>().unwrap()
    };
    let row =
        |dialog: &adw::AlertDialog, title| titled::<adw::EntryRow>(dialog.upcast_ref(), title);
    let dialog = ask();
    let can_add = |dialog: &adw::AlertDialog| dialog.is_response_enabled("add");
    let (own, new) = (row(&dialog, "Your Name").unwrap(), row(&dialog, "New Profile").unwrap());
    assert!(!can_add(&dialog));
    new.set_text("Taras");
    assert!(!can_add(&dialog), "the first name is missing");
    own.set_text("taras");
    assert!(!can_add(&dialog), "they are the same");
    own.set_text("Olena");
    assert!(can_add(&dialog));
    press(&dialog, "default");
    assert_eq!(w.profile.name(), "Taras", "who was added goes on");
    assert!(is_offered(&w));

    wait(|| w.window.visible_dialog().is_none(), Duration::from_secs(2));
    let dialog = ask();
    assert!(row(&dialog, "Your Name").is_none(), "it is known");
    row(&dialog, "New Profile").unwrap().set_text("OLENA");
    assert!(!can_add(&dialog));
    dialog.force_close();

    wait(|| w.window.visible_dialog().is_none(), Duration::from_secs(2));
    w.window.lookup_action("reset-practice").unwrap().activate(None);
    let dialog = w.window.visible_dialog().and_downcast::<adw::AlertDialog>().unwrap();
    assert!(dialog.body().contains("Taras"), "it says whose progress goes");
    dialog.force_close();
    forget(&w);
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn deleting_the_current_profile_moves_on() {
    let w = open_learn("ProfileDelete");
    let taras = two(&w);
    w.switch_profile(&taras);
    settings::record(&w.learner().settings, "flag:asia", Score { points: 3, millis: None });
    w.delete_profile(&taras);
    assert_eq!(w.learner().id, "main");
    assert_eq!(profiles::current(&w.settings), "main");
    assert!(!is_offered(&w));
    assert_eq!(settings::best(&settings::open_personal(&taras), "flag:asia").points, 0);
    settings::record(&w.learner().settings, "flag:asia", Score { points: 7, millis: None });
    w.delete_profile("main");
    assert_eq!(profiles::list(&w.settings).len(), 1, "the last one stays");
    assert_eq!(settings::best(&w.learner().settings, "flag:asia").points, 7);
    w.learner().settings.reset("best-scores");
    forget(&w);
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn profiles_are_managed() {
    let w = open_learn("ProfileManage");
    two(&w);
    w.window.lookup_action("manage-profiles").unwrap().activate(None);
    let dialog = w.window.visible_dialog().unwrap();
    let rows = || all::<adw::EntryRow>(dialog.upcast_ref());
    let names = || rows().iter().map(|row| row.text().to_string()).collect::<Vec<_>>();
    assert_eq!(names(), ["Olena", "Taras"]);
    let rename = |to: &str| {
        rows()[0].set_text(to);
        rows()[0].emit_by_name::<()>("apply", &[]);
    };
    rename("taras");
    assert!(rows()[0].has_css_class("error"));
    assert_eq!(w.profile.name(), "Olena");
    rename("Olha");
    assert!(!rows()[0].has_css_class("error"));
    assert_eq!(w.profile.name(), "Olha");

    let bins = || {
        let buttons = all::<gtk::Button>(dialog.upcast_ref()).into_iter();
        buttons
            .filter(|b| b.icon_name().as_deref() == Some("user-trash-symbolic"))
            .collect::<Vec<_>>()
    };
    bins()[0].emit_clicked();
    let question = w.window.visible_dialog().and_downcast::<adw::AlertDialog>().unwrap();
    assert!(question.heading().unwrap().contains("Olha"));
    press(&question, "destructive-action");
    assert_eq!(names(), ["Taras"]);
    assert!(!bins()[0].is_sensitive(), "the last one stays");
    assert_ne!(w.learner().id, "main");
    dialog.force_close();
    forget(&w);
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn no_game_starts_behind_a_dialog() {
    let w = open_learn("ProfileBehind");
    let s = Duration::from_secs;
    two(&w);
    for name in ["add-profile", "manage-profiles"] {
        w.start_game(Setup { year: Some(1914), ..Ready::World.setup() });
        assert!(!w.games.root.is_sensitive(), "it is loading");
        w.window.lookup_action(name).unwrap().activate(None);
        assert!(wait(|| w.games.root.is_sensitive(), s(20)));
        wait(|| w.is_playing(), s(1));
        assert!(!w.is_playing(), "{name}");
        w.window.visible_dialog().unwrap().force_close();
        assert!(wait(|| w.window.visible_dialog().is_none(), s(2)));
    }
    forget(&w);
    w.window.destroy();
}

#[gtk::test]
#[ignore = "needs a display"]
fn a_click_in_the_menu_switches() {
    let w = open_learn("ProfileMenu");
    let taras = two(&w);
    w.profile.root.popup();
    let popover = w.profile.root.popover().unwrap();
    assert!(wait(|| popover.is_mapped(), Duration::from_secs(5)));
    let says = |widget: &gtk::Widget, text: &str| {
        all::<gtk::Label>(widget).iter().any(|label| label.label() == text)
    };
    let items = all::<gtk::Widget>(popover.upcast_ref()).into_iter();
    let item = items.filter(|item| item.type_().name() == "GtkModelButton");
    let item = item.into_iter().find(|item| says(item, "Taras")).unwrap();
    item.emit_by_name::<()>("clicked", &[]);
    assert!(wait(|| w.learner().id == taras, Duration::from_secs(2)));
    assert!(wait(|| !w.profile.root.is_active(), Duration::from_secs(2)), "the menu closes");
    w.profile.root.popup();
    assert!(wait(|| w.profile.root.popover().unwrap().is_mapped(), Duration::from_secs(5)));
    forget(&w);
    w.window.destroy();
}
