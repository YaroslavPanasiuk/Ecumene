//! Chooses who is playing.

use std::cell::RefCell;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::i18n::{tr, trf};
use crate::mode_ui::Face;
use crate::profiles::{self, MAX_NAME, NameError, Profile};

/// The most characters of a name that are shown on the button.
const SHOWN: i32 = 16;

/// Says who is playing, and has a menu to change that.
pub struct Button {
    pub root: gtk::MenuButton,
    face: Face,
    /// Who is in the menu, and the id of whoever is playing.
    shown: RefCell<(Vec<Profile>, String)>,
}

impl Button {
    pub fn new() -> Self {
        let face = Face::new("avatar-default-symbolic", "");
        face.label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        face.label.set_max_width_chars(SHOWN);
        let root = gtk::MenuButton::builder()
            .child(&face.root)
            .always_show_arrow(true)
            .visible(false)
            .css_classes(["over-map"])
            .build();
        Self { root, face, shown: Default::default() }
    }

    pub fn update(&self, profiles: &[Profile], current: &str) {
        let shown = (profiles.to_vec(), current.to_string());
        if *self.shown.borrow() == shown {
            return; // A new menu would close the one that is open.
        }
        self.shown.replace(shown);
        let name = profiles.iter().find(|profile| profile.id == current);
        let name = name.map_or("", |profile| &profile.name);
        self.face.label.set_label(name);
        // Translators: who is playing. {} is the name of a person.
        let text = trf("Profile: {}", &[name]);
        self.root.set_tooltip_text(Some(&text));
        self.root.update_property(&[gtk::accessible::Property::Label(&text)]);
        self.root.set_menu_model(Some(&menu(profiles)));
    }

    pub fn set_narrow(&self, is_narrow: bool) {
        self.face.set_narrow(is_narrow);
    }

    #[cfg(test)]
    pub fn name(&self) -> String {
        self.face.label.label().into()
    }
}

fn menu(profiles: &[Profile]) -> gio::Menu {
    let people = gio::Menu::new();
    for Profile { id, name } in profiles {
        // A single underscore would mark a key.
        let item = gio::MenuItem::new(Some(&name.replace('_', "__")), None);
        item.set_action_and_target_value(Some("win.profile"), Some(&id.to_variant()));
        people.append_item(&item);
    }
    let more = gio::Menu::new();
    more.append(Some(&tr("_Add Profile…")), Some("win.add-profile"));
    let menu = gio::Menu::new();
    menu.append_section(None, &people);
    menu.append_section(None, &more);
    menu
}

/// Asks for the name of someone new, and the first time also for that of whoever has played until now. `added` is
/// told the new id.
pub fn present_add(
    parent: &impl IsA<gtk::Widget>,
    settings: &gio::Settings,
    added: impl Fn(String) + 'static,
) {
    let entry = |title: String| {
        let entry = adw::EntryRow::builder().title(title).activates_default(true).build();
        entry.set_max_length(MAX_NAME as i32);
        entry
    };
    let is_first = profiles::list(settings).is_empty();
    let own = is_first.then(|| entry(tr("Your Name")));
    let new = entry(tr("New Profile"));
    let rows = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"]);
    let rows = rows.build();
    own.iter().chain([&new]).for_each(|row| rows.append(row));
    let problem = gtk::Label::builder()
        .label(tr("There is already a profile with this name"))
        .wrap(true)
        .visible(false)
        .css_classes(["error", "caption"])
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.append(&rows);
    content.append(&problem);
    let body =
        is_first.then(|| tr("Everyone has their own progress and best scores. Yours stay yours."));
    let dialog = adw::AlertDialog::builder()
        .heading(tr("Add Profile"))
        .body(body.unwrap_or_default())
        .extra_child(&content)
        .default_response("add")
        .close_response("cancel")
        .build();
    dialog.add_responses(&[("cancel", &tr("_Cancel")), ("add", &tr("_Add"))]);
    dialog.set_response_appearance("add", adw::ResponseAppearance::Suggested);
    dialog.set_response_enabled("add", false);
    for row in own.iter().chain([&new]) {
        row.connect_changed(glib::clone!(
            #[weak]
            dialog,
            #[weak]
            new,
            #[weak]
            problem,
            #[strong]
            own,
            #[strong]
            settings,
            move |_| {
                let own = own.as_ref().map(|row| row.text());
                let result = profiles::can_add(&settings, own.as_deref(), &new.text());
                dialog.set_response_enabled("add", result.is_ok());
                problem.set_visible(result == Err(NameError::Taken));
            }
        ));
    }
    let first = own.as_ref().unwrap_or(&new).clone();
    let settings = settings.clone();
    dialog.connect_response(Some("add"), move |_, _| {
        let own = own.as_ref().map(|row| row.text());
        if let Ok(id) = profiles::add(&settings, own.as_deref(), &new.text()) {
            added(id);
        }
    });
    dialog.present(Some(parent));
    first.grab_focus();
}
