//! The timeline on the map, which chooses the year of an old map.

use std::rc::Rc;

use adw::prelude::*;
use atlas_core::history::YEARS;
use gtk::{gdk, gio, glib, pango};

use crate::hover::{year, year_note};
use crate::i18n::tr;
use crate::pane::GOOD_BORDERS;
use crate::settings;

/// Where the timeline itself is not wider than this, not every stop has its year below it.
const NARROW: &str = "max-width: 860sp";
/// The least that it needs, in pixels.
const LEAST: (i32, i32) = (300, 40);

/// The year that many stops away, at most the first or last.
pub fn step(year: i32, by: i32) -> i32 {
    let at = YEARS.iter().position(|y| *y == year).unwrap_or(0) as i32;
    YEARS[(at + by).clamp(0, YEARS.len() as i32 - 1) as usize]
}

/// A year and what it stands for, on one line.
fn spoken(shown: i32) -> String {
    format!("{} · {}", year(shown), year_note(shown))
}

/// Tells about a year: the year itself is large, and that its borders are estimates is faint.
fn explanation(shown: i32) -> gtk::Label {
    let year = year(shown);
    let mut text = format!("{year} {}", year_note(shown));
    let attributes = pango::AttrList::new();
    let part = |mut attribute: pango::Attribute, from: usize, to: usize| {
        attribute.set_start_index(from as u32);
        attribute.set_end_index(to as u32);
        attributes.insert(attribute);
    };
    part(pango::AttrInt::new_weight(pango::Weight::Bold).into(), 0, year.len());
    part(pango::AttrFloat::new_scale(1.4).into(), 0, year.len());
    if shown < GOOD_BORDERS {
        let end = text.len();
        text += &format!(" · {}", tr("Borders are estimates"));
        part(pango::AttrInt::new_foreground_alpha(u16::MAX / 5 * 3).into(), end, text.len());
    }
    gtk::Label::builder()
        .label(text)
        .attributes(&attributes)
        .wrap(true)
        .justify(gtk::Justification::Center)
        .build()
}

pub struct Timeline {
    pub root: adw::BreakpointBin,
    /// Holds the buttons.
    pub stops: gtk::Box,
    buttons: Vec<(i32, gtk::ToggleButton)>,
    previous: gtk::Button,
    next: gtk::Button,
    /// Between the first and the last year where there is little room.
    chosen: gtk::Label,
    /// Tells about the chosen year, or another one while the pointer is on it. It has a page for each, so
    /// that it always has room for the longest text and nothing moves.
    heading: gtk::Stack,
    settings: gio::Settings,
}

impl Timeline {
    pub fn new(settings: &gio::Settings) -> Rc<Self> {
        let stops = gtk::Box::builder().homogeneous(true).hexpand(true).build();
        stops.add_css_class("stops");
        let label = |year: i32| {
            let text = crate::hover::year(year);
            gtk::Label::builder().label(text).css_classes(["caption", "numeric"]).build()
        };
        let years: Vec<gtk::Label> = YEARS.iter().map(|year| label(*year)).collect();
        let mut buttons: Vec<(i32, gtk::ToggleButton)> = vec![];
        for (year, label) in YEARS.iter().zip(&years) {
            let dot = gtk::Box::builder().halign(gtk::Align::Center).css_classes(["dot"]).build();
            let content = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(4)
                .margin_top(6)
                .margin_bottom(6)
                .build();
            content.append(&dot);
            content.append(label);
            let button = gtk::ToggleButton::builder()
                .child(&content)
                // Not "button", whose padding in some themes leaves no room for all stops.
                .css_name("stop")
                .accessible_role(gtk::AccessibleRole::Radio)
                .build();
            button.update_property(&[gtk::accessible::Property::Label(&spoken(*year))]);
            button.set_group(buttons.first().map(|(_, first)| first));
            stops.append(&button);
            buttons.push((*year, button));
        }
        let arrow = |icon: &str, text: String| {
            gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(text)
                .valign(gtk::Align::Center)
                .visible(false)
                .css_classes(["flat", "circular"])
                .build()
        };
        let previous = arrow("go-previous-symbolic", tr("Previous Year"));
        let next = arrow("go-next-symbolic", tr("Next Year"));
        let chosen = label(YEARS[0]);
        chosen.add_css_class("chosen");
        let few = gtk::CenterBox::builder().visible(false).build();
        few.set_start_widget(Some(&label(YEARS[0])));
        few.set_center_widget(Some(&chosen));
        few.set_end_widget(Some(&label(YEARS[YEARS.len() - 1])));
        let middle = gtk::Box::new(gtk::Orientation::Vertical, 2);
        middle.append(&stops);
        middle.append(&few);
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        line.append(&previous);
        line.append(&middle);
        line.append(&next);
        let heading = gtk::Stack::new();
        for year in YEARS {
            heading.add_named(&explanation(year), Some(&year.to_string()));
        }
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(4)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(8)
            .margin_end(8)
            .css_classes(["timeline"])
            .build();
        content.append(&heading);
        content.append(&line);

        let (width, height) = LEAST;
        let root = adw::BreakpointBin::builder()
            .child(&content)
            .width_request(width)
            .height_request(height)
            .valign(gtk::Align::End)
            // Not the content, whose shadow would be cut off.
            .css_classes(["over-map"])
            .build();
        let narrow = adw::BreakpointCondition::parse(NARROW).expect("valid condition");
        let narrow = adw::Breakpoint::new(narrow);
        for label in &years {
            narrow.add_setter(label, "visible", Some(&false.to_value()));
        }
        for widget in [previous.upcast_ref::<gtk::Widget>(), next.upcast_ref(), few.upcast_ref()] {
            narrow.add_setter(widget, "visible", Some(&true.to_value()));
        }
        root.add_breakpoint(narrow.clone());
        ltr(root.upcast_ref());

        let settings = settings.clone();
        let this =
            Rc::new(Self { root, stops, buttons, previous, next, chosen, heading, settings });
        this.connect();
        this.update();
        // Before the arrows are hidden.
        narrow.connect_unapply(glib::clone!(
            #[weak]
            this,
            move |_| {
                if this.previous.is_focus() || this.next.is_focus() {
                    this.focus_chosen();
                }
            }
        ));
        this
    }

    fn connect(self: &Rc<Self>) {
        for (year, button) in &self.buttons {
            let year = *year;
            button.connect_toggled(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |button| {
                    if button.is_active() {
                        this.choose(year);
                    }
                }
            ));
            let pointer = gtk::EventControllerMotion::new();
            pointer.connect_enter(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_, _, _| this.explain(Some(year))
            ));
            pointer.connect_leave(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_| this.explain(None)
            ));
            button.add_controller(pointer);
        }
        for (button, by) in [(&self.previous, -1), (&self.next, 1)] {
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_| this.choose(step(settings::history_year(&this.settings), by))
            ));
        }
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                let year = settings::history_year(&this.settings);
                this.choose(match key {
                    gdk::Key::Left | gdk::Key::KP_Left => step(year, -1),
                    gdk::Key::Right | gdk::Key::KP_Right => step(year, 1),
                    gdk::Key::Home | gdk::Key::KP_Home => YEARS[0],
                    gdk::Key::End | gdk::Key::KP_End => YEARS[YEARS.len() - 1],
                    _ => return glib::Propagation::Proceed,
                });
                glib::Propagation::Stop
            }
        ));
        self.stops.add_controller(keys);
        self.settings.connect_changed(
            Some(settings::YEAR),
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_, _| this.update()
            ),
        );
    }

    fn choose(&self, year: i32) {
        // What is shown at first is not saved yet.
        if year == settings::history_year(&self.settings) {
            return;
        }
        if let Err(error) = self.settings.set_int(settings::YEAR, year) {
            glib::g_warning!("ecumene", "cannot save the year: {error}");
        }
    }

    /// Shows which year is chosen. Only that stop can be reached with Tab, and it takes over the focus.
    fn update(&self) {
        let year = settings::history_year(&self.settings);
        let is_first = year == YEARS[0];
        let is_last = year == YEARS[YEARS.len() - 1];
        // An arrow that leads nowhere would lose the focus.
        let has_focus = self.stops.focus_child().is_some()
            || is_first && self.previous.is_focus()
            || is_last && self.next.is_focus();
        for (stop, button) in &self.buttons {
            if *stop == year {
                button.set_focusable(true);
                button.set_active(true);
            }
        }
        if has_focus {
            self.focus_chosen();
        }
        for (stop, button) in &self.buttons {
            button.set_focusable(*stop == year);
            // Toggle buttons only tell that they are pressed, which means nothing for this role.
            let checked = match *stop == year {
                true => gtk::AccessibleTristate::True,
                false => gtk::AccessibleTristate::False,
            };
            button.update_state(&[gtk::accessible::State::Checked(checked)]);
        }
        self.previous.set_sensitive(!is_first);
        self.next.set_sensitive(!is_last);
        self.chosen.set_label(&crate::hover::year(year));
        self.chosen.set_visible(self.previous.is_sensitive() && self.next.is_sensitive());
        self.explain(None);
    }

    fn focus_chosen(&self) {
        let year = settings::history_year(&self.settings);
        if let Some((_, button)) = self.buttons.iter().find(|(stop, _)| *stop == year) {
            button.grab_focus();
        }
    }

    /// Makes room for everything at a width. The root does not ask its content for that itself.
    pub fn fit(&self, width: i32) {
        if let Some(content) = self.root.child() {
            let (_, height, _, _) = content.measure(gtk::Orientation::Vertical, width);
            self.root.set_height_request(height);
        }
    }

    /// Tells about a year, or else about the chosen one.
    fn explain(&self, year: Option<i32>) {
        let year = year.unwrap_or_else(|| settings::history_year(&self.settings));
        self.heading.set_visible_child_name(&year.to_string());
    }

    #[cfg(test)]
    pub fn explained(&self) -> String {
        let shown = self.heading.visible_child().and_downcast::<gtk::Label>();
        shown.map(|label| label.label().into()).unwrap_or_default()
    }

    #[cfg(test)]
    pub fn active(&self) -> Option<i32> {
        self.buttons.iter().find(|(_, button)| button.is_active()).map(|(year, _)| *year)
    }

    #[cfg(test)]
    pub fn stop(&self, year: i32) -> &gtk::ToggleButton {
        &self.buttons.iter().find(|(stop, _)| *stop == year).unwrap().1
    }
}

/// Time runs from left to right in every language.
fn ltr(widget: &gtk::Widget) {
    widget.set_direction(gtk::TextDirection::Ltr);
    std::iter::successors(widget.first_child(), |child| child.next_sibling())
        .for_each(|child| ltr(&child));
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use glib::translate::{ToGlibPtr, from_glib_full};

    use super::*;

    #[test]
    fn steps_stop_at_the_ends() {
        assert_eq!([step(1914, 1), step(1914, -1)], [1938, 1880]);
        assert_eq!([step(1989, 1), step(-1250, -1)], [1989, -1250]);
        assert_eq!([step(1914, -99), step(1914, 99)], [-1250, 1989]);
    }

    #[test]
    fn a_stop_is_read_out_with_its_note() {
        assert_eq!(spoken(1938), "1938 · Before the Second World War");
    }

    fn labels(of: &gtk::Widget, found: &mut Vec<gtk::Label>) {
        found.extend(of.downcast_ref::<gtk::Label>().filter(|label| label.is_mapped()).cloned());
        let children = std::iter::successors(of.first_child(), |child| child.next_sibling());
        children.for_each(|child| labels(&child, found));
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_chosen_year_is_read_out_as_chosen() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        adw::init().unwrap();
        let settings = settings::open();
        let timeline = Timeline::new(&settings);
        for chosen in [1914, 800] {
            settings.set_int(settings::YEAR, chosen).unwrap();
            for (year, stop) in &timeline.buttons {
                let is_chosen = std::ffi::c_int::from(*year == chosen);
                let stop: &gtk::Accessible = stop.upcast_ref();
                // SAFETY: the state takes one number, and the answer is null or a text to free.
                let problem: Option<glib::GString> = unsafe {
                    from_glib_full(gtk::ffi::gtk_test_accessible_check_state(
                        stop.to_glib_none().0,
                        gtk::ffi::GTK_ACCESSIBLE_STATE_CHECKED,
                        is_chosen,
                    ))
                };
                assert_eq!(problem, None, "{year} while {chosen} is chosen");
            }
        }
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_focus_goes_on_when_an_arrow_does_not() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        adw::init().unwrap();
        let settings = settings::open();
        let timeline = Timeline::new(&settings);
        let clamp = adw::Clamp::builder().maximum_size(436).child(&timeline.root).build();
        let window = gtk::Window::builder().child(&clamp).default_width(1200).build();
        window.present();
        let settle = || {
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(500) {
                glib::MainContext::default().iteration(false);
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        settle();
        for (arrow, before, end) in
            [(&timeline.next, 1938, 1989), (&timeline.previous, -500, -1250)]
        {
            settings.set_int(settings::YEAR, before).unwrap();
            assert!(arrow.grab_focus());
            arrow.emit_clicked();
            assert!(timeline.stop(end).is_focus(), "there is nothing after {end}");
        }
        // Where there is room again, the arrows go away.
        assert!(timeline.next.grab_focus());
        clamp.set_maximum_size(1176);
        settle();
        assert!(!timeline.next.is_visible());
        assert!(timeline.stop(-1250).is_focus());
        window.destroy();
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_heading_does_not_move() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        adw::init().unwrap();
        crate::load_style();
        let timeline = Timeline::new(&settings::open());
        for width in [1200, 360] {
            let heights = YEARS.map(|year| {
                timeline.explain(Some(year));
                timeline.root.child().unwrap().measure(gtk::Orientation::Vertical, width).1
            });
            assert_eq!(heights, [heights[0]; YEARS.len()], "at {width}");
        }
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_style_has_no_errors() {
        use std::cell::RefCell;
        gtk::init().unwrap();
        let errors = Rc::new(RefCell::new(vec![]));
        let css = gtk::CssProvider::new();
        let found = errors.clone();
        css.connect_parsing_error(move |_, at, error| {
            found.borrow_mut().push(format!("{}: {error}", at.start_location().lines() + 1));
        });
        css.load_from_string(include_str!("style.css"));
        assert_eq!(*errors.borrow(), Vec::<String>::new());
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn the_timeline_fits_its_room() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        adw::init().unwrap();
        crate::load_style();
        // As a theme may do, which goes before the app's own style.
        let theme = gtk::CssProvider::new();
        theme.load_from_string("button { padding: 6px 12px; min-width: 24px; }");
        let display = gdk::Display::default().unwrap();
        let priority = gtk::STYLE_PROVIDER_PRIORITY_USER;
        gtk::style_context_add_provider_for_display(&display, &theme, priority);
        let settings = settings::open();
        let timeline = Timeline::new(&settings);
        let window = gtk::Window::builder().default_width(1200).build();
        window.present();
        let all = YEARS.map(crate::hover::year).to_vec();
        for (width, year, shown) in [
            (1176, 1914, all.clone()),
            (880, 565, all.clone()),
            (436, 1914, vec!["1250 BC".into(), "1914".into(), "1989".into()]),
            (336, 1989, vec!["1250 BC".into(), "1989".into()]),
        ] {
            settings.set_int(settings::YEAR, year).unwrap();
            let clamp = adw::Clamp::builder().maximum_size(width).tightening_threshold(width);
            window.set_child(gtk::Widget::NONE);
            let clamp = clamp.child(&timeline.root).build();
            window.set_child(Some(&clamp));
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(500) {
                gtk::glib::MainContext::default().iteration(false);
                std::thread::sleep(Duration::from_millis(2));
            }
            assert_eq!(timeline.root.width(), width);
            for (year, stop) in &timeline.buttons {
                let bounds = stop.compute_bounds(&timeline.root).unwrap();
                let is_inside = bounds.x() >= 0.0 && bounds.x() + bounds.width() <= width as f32;
                assert!(is_inside, "{year} at {width}: {bounds:?}");
            }
            let bounds = timeline.next.compute_bounds(&timeline.root).unwrap();
            assert!(bounds.x() + bounds.width() <= width as f32, "at {width}: {bounds:?}");
            let mut found = vec![];
            labels(timeline.root.upcast_ref(), &mut found);
            found.retain(|label| !label.is_ancestor(&timeline.heading));
            let texts: Vec<String> = found.iter().map(|label| label.label().into()).collect();
            assert_eq!(texts, shown, "at {width}");
            let ends = |label: &gtk::Label| {
                let bounds = label.compute_bounds(&timeline.root).unwrap();
                let text = label.layout().pixel_size().0 as f32;
                assert!(text <= bounds.width() + 0.5, "{} is cut off", label.label());
                (bounds.x() + (bounds.width() - text) / 2.0, text)
            };
            for pair in found.windows(2) {
                let ((x, text), (next, _)) = (ends(&pair[0]), ends(&pair[1]));
                assert!(x + text < next, "{} meets {}", pair[0].label(), pair[1].label());
            }
            clamp.set_child(gtk::Widget::NONE);
        }
        window.destroy();
    }
}
