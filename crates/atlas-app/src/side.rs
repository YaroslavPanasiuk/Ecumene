//! The card over the map with the details or the games.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;

/// Of the card, in pixels, where the map is seen beside it.
pub const WIDTH: i32 = 340;
/// Between the card and what is around it.
pub const MARGIN: i32 = 12;
/// How long it takes to slide in, in milliseconds.
const SLIDE: u32 = 200;

type Told = RefCell<Vec<Rc<dyn Fn()>>>;

pub struct Side {
    pub root: gtk::Revealer,
    card: adw::Clamp,
    is_narrow: Cell<bool>,
    /// Told when it opens or closes.
    opened: Told,
    /// Told when the window becomes narrow or wide.
    narrowed: Told,
}

impl Side {
    pub fn new(content: &impl IsA<gtk::Widget>) -> Rc<Self> {
        content.add_css_class("floating");
        content.add_css_class("side");
        content.set_overflow(gtk::Overflow::Hidden);
        let card = adw::Clamp::builder().child(content).build();
        let root = gtk::Revealer::builder()
            .child(&card)
            .transition_type(gtk::RevealerTransitionType::SlideLeft)
            .transition_duration(SLIDE)
            .valign(gtk::Align::Start)
            .margin_start(MARGIN)
            .margin_end(MARGIN)
            .visible(false)
            .build();
        // Closed, it neither takes clicks nor the focus.
        root.connect_child_revealed_notify(|root| {
            root.set_visible(root.reveals_child() || root.is_child_revealed());
        });
        let this = Rc::new(Self {
            root,
            card,
            is_narrow: Cell::new(true),
            opened: Default::default(),
            narrowed: Default::default(),
        });
        this.set_narrow(false);
        this
    }

    pub fn is_open(&self) -> bool {
        self.root.reveals_child()
    }

    pub fn set_open(&self, is_open: bool) {
        if self.is_open() == is_open {
            return;
        }
        if is_open {
            self.root.set_visible(true);
        }
        self.root.set_reveal_child(is_open);
        if !is_open && !self.root.is_child_revealed() {
            self.root.set_visible(false); // It was closed before it began to open.
        }
        tell(&self.opened);
    }

    /// Whether the card covers the map.
    pub fn is_narrow(&self) -> bool {
        self.is_narrow.get()
    }

    pub fn set_narrow(&self, is_narrow: bool) {
        if self.is_narrow.replace(is_narrow) == is_narrow {
            return;
        }
        let (width, least) = if is_narrow { (i32::MAX, -1) } else { (WIDTH, WIDTH) };
        self.card.set_maximum_size(width);
        self.card.set_tightening_threshold(width);
        self.card.set_width_request(least);
        self.root.set_halign(if is_narrow { gtk::Align::Fill } else { gtk::Align::End });
        tell(&self.narrowed);
    }

    pub fn connect_opened(&self, told: impl Fn() + 'static) {
        self.opened.borrow_mut().push(Rc::new(told));
    }

    pub fn connect_narrowed(&self, told: impl Fn() + 'static) {
        self.narrowed.borrow_mut().push(Rc::new(told));
    }
}

/// Whoever is told may open or close it again.
fn tell(told: &Told) {
    let told = told.borrow().clone();
    told.iter().for_each(|told| told());
}
