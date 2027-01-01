//! Rows to choose one of several things, whose texts are always shown in full.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

/// Something to choose.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub name: String,
    /// What the name does not say, or nothing.
    pub note: String,
}

impl From<String> for Choice {
    fn from(name: String) -> Self {
        Self { name, note: String::new() }
    }
}

/// Below this many letters in a line, notes in the open list wrap.
const NOTE_WIDTH: i32 = 48;

/// What is chosen wraps in the closed row if it has more letters, to leave room for the title.
const CLOSED_WIDTH: i32 = 18;

/// A row to choose one of these. Only the open list shows their notes. What is chosen wraps in the closed row if it
/// has more than `width` letters. A third line would be cut off there.
pub fn plain_combo(title: String, choices: Vec<Choice>, width: i32) -> adw::ComboRow {
    let names: Vec<&str> = choices.iter().map(|choice| choice.name.as_str()).collect();
    let names = gtk::StringList::new(&names);
    let row = adw::ComboRow::builder().title(title).use_markup(false).build();
    // The standard ones cut texts off after 20 letters.
    row.set_factory(Some(&closed(width)));
    row.set_list_factory(Some(&open(&row, choices)));
    row.set_model(Some(&names));
    row
}

/// The same, but if any has a note, the row also shows that of the one that is chosen.
pub fn combo(title: String, choices: Vec<Choice>) -> adw::ComboRow {
    let row = plain_combo(title, choices.clone(), CLOSED_WIDTH);
    if choices.iter().any(|choice| !choice.note.is_empty()) {
        row.bind_property("selected", &row, "subtitle")
            .transform_to(move |_, chosen: u32| {
                Some(choices.get(chosen as usize).map(|c| c.note.clone()).unwrap_or_default())
            })
            .sync_create()
            .build();
    }
    row
}

/// For rows inside a popover: gives the focus back to the row when its list closes. GTK gives it to the button
/// that opened the popover.
pub fn keep_focus(row: &adw::ComboRow) {
    let Some(list) = popover_in(row.upcast_ref()) else { return };
    let row = row.downgrade();
    list.connect_closed(move |_| {
        let row = row.clone();
        // Right after GTK has moved it, and before anything else that a choice may lead to.
        glib::idle_add_local_full(glib::Priority::HIGH, move || {
            if let Some(row) = row.upgrade().filter(|row| row.is_mapped()) {
                row.grab_focus();
            }
            glib::ControlFlow::Break
        });
    });
}

fn popover_in(widget: &gtk::Widget) -> Option<gtk::Popover> {
    let mut child = widget.first_child();
    while let Some(widget) = child {
        let found = widget.downcast_ref().cloned().or_else(|| popover_in(&widget));
        if found.is_some() {
            return found;
        }
        child = widget.next_sibling();
    }
    None
}

fn text(classes: &[&str]) -> gtk::Label {
    gtk::Label::builder()
        .wrap(true)
        .natural_wrap_mode(gtk::NaturalWrapMode::None)
        .css_classes(classes)
        .build()
}

fn name_of(item: &gtk::ListItem) -> glib::GString {
    item.item().and_downcast::<gtk::StringObject>().map(|name| name.string()).unwrap_or_default()
}

/// Where a line of the open list is among all choices, of which a search leaves only some.
fn position_of(item: &gtk::ListItem, row: &adw::ComboRow) -> Option<u32> {
    let (item, all) = (item.item()?, row.model()?);
    (0..all.n_items()).find(|at| all.item(*at).as_ref() == Some(&item))
}

/// Shows what is chosen, at the end of the row.
fn closed(max_width: i32) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let name = text(&[]);
        name.set_xalign(1.0);
        name.set_justify(gtk::Justification::Right);
        item.set_child(Some(&name));
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        if let Some(name) = item.child().and_downcast::<gtk::Label>() {
            let text = name_of(item);
            // A little more, as some letters are wider than others.
            let width = (text.chars().count() as i32 + 2).min(max_width);
            name.set_width_chars(width);
            name.set_max_width_chars(width);
            name.set_label(&text);
        }
    });
    factory
}

/// Shows everything there is to choose, with notes, and a check mark at what is chosen.
fn open(row: &adw::ComboRow, choices: Vec<Choice>) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    // Lines of the list are used again for other choices, and then follow no longer.
    let following: Rc<RefCell<HashMap<gtk::ListItem, glib::Binding>>> = Default::default();
    let row = row.downgrade();
    factory.connect_bind(glib::clone!(
        #[strong]
        following,
        move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
            let Some(row) = row.upgrade() else { return };
            let Some(position) = position_of(item, &row) else { return };
            let texts = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .hexpand(true)
                .valign(gtk::Align::Center)
                .build();
            let name = text(&[]);
            name.set_label(&name_of(item));
            name.set_xalign(0.0);
            texts.append(&name);
            let note = choices.get(position as usize).map(|choice| choice.note.as_str());
            if let Some(note) = note.filter(|note| !note.is_empty()) {
                let label = text(&["caption", "dimmed"]);
                label.set_label(note);
                label.set_xalign(0.0);
                label.set_max_width_chars(NOTE_WIDTH);
                texts.append(&label);
            }
            let check = gtk::Image::from_icon_name("object-select-symbolic");
            let binding = row
                .bind_property("selected", &check, "opacity")
                .transform_to(move |_, chosen: u32| Some(f64::from(u8::from(chosen == position))))
                .sync_create()
                .build();
            following.borrow_mut().insert(item.clone(), binding);
            let line = gtk::Box::builder().spacing(12).build();
            line.append(&texts);
            line.append(&check);
            item.set_child(Some(&line));
        }
    ));
    factory.connect_unbind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        if let Some(binding) = following.borrow_mut().remove(item) {
            binding.unbind();
        }
        item.set_child(gtk::Widget::NONE);
    });
    factory
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gtk::pango;

    use super::*;

    fn labels(of: &gtk::Widget, found: &mut Vec<gtk::Label>) {
        if let Some(label) = of.downcast_ref::<gtk::Label>()
            && label.is_mapped()
        {
            found.push(label.clone());
        }
        let mut child = of.first_child();
        while let Some(widget) = child {
            labels(&widget, found);
            child = widget.next_sibling();
        }
    }

    fn pass_time() {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(400) {
            glib::MainContext::default().iteration(false);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn texts_are_never_cut_off() {
        adw::init().unwrap();
        const LONG: &str = "UN Members and Observers";
        const NOTE: &str = "The Mongols complete their conquest of China";
        let noted = Choice { name: "1279".into(), note: NOTE.into() };
        let row = combo("Count as Countries".into(), vec![noted, LONG.to_string().into()]);
        assert_eq!(row.subtitle().as_deref(), Some(NOTE), "the note of what is chosen");
        row.set_selected(1);
        assert_eq!(row.subtitle().as_deref(), Some(""));
        let list = gtk::ListBox::new();
        list.append(&row);
        let window = gtk::Window::builder().default_width(360).child(&list).build();
        window.present();
        pass_time();
        let check = |times: usize, text: &str| {
            let mut all = vec![];
            labels(window.upcast_ref(), &mut all);
            let shown: Vec<_> = all.iter().filter(|label| label.label() == text).collect();
            assert_eq!(shown.len(), times, "{text}");
            for label in shown {
                assert_eq!(label.ellipsize(), pango::EllipsizeMode::None, "{text}");
                assert!(!label.layout().is_ellipsized(), "{text}");
            }
        };
        check(1, LONG);
        adw::prelude::ActionRowExt::activate(&row);
        pass_time();
        check(2, LONG);
        check(1, NOTE);

        // The narrowest row there is, next to an explanation.
        gtk::Settings::default().unwrap().set_gtk_font_name(Some("Sans 11"));
        let row = combo("Countries".into(), vec![LONG.to_string().into()]);
        row.set_subtitle("Territories that are not listed join their country");
        let list = gtk::ListBox::new();
        list.append(&row);
        window.set_child(Some(&adw::Clamp::builder().maximum_size(312).child(&list).build()));
        pass_time();
        let mut all = vec![];
        labels(row.upcast_ref(), &mut all);
        let title = all.iter().find(|label| label.label() == "Countries").unwrap();
        assert_eq!(title.layout().line_count(), 1, "what is chosen leaves room for the title");
        window.destroy();
    }
}
