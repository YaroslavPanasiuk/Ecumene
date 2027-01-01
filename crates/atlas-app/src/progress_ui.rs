//! What the player knows, beside the map in Learn.

use std::rc::Rc;

use adw::prelude::*;
use atlas_core::continents::Continent;
use atlas_core::lists::CountryList;
use atlas_core::progress::{FULL, Level, Step};
use atlas_core::ready::Ready;
use atlas_core::setup::{Catalog, Setup, Topic};
use gtk::{gdk, glib};

use crate::game_menu::{continent_name, topic_name};
use crate::i18n::{tr, trf};
use crate::map::colors::Theme;

fn step_name(step: Step) -> String {
    match step {
        // Translators: how well the player knows a country: no question about it was answered yet.
        Step::NotAsked => tr("Not asked"),
        // Translators: how well the player knows a country: it needs practice.
        Step::Practise => tr("Practise"),
        // Translators: how well the player knows a country: several answers were right.
        Step::Learning => tr("Learning"),
        // Translators: how well the player knows a country: well.
        Step::Known => tr("Known"),
    }
}

/// The step with the exact score. Nothing stands for a country that has no question.
pub fn level_text(level: Option<Level>) -> String {
    match level {
        Some(level @ Level::Asked(score)) => {
            let parts = [&step_name(level.step()), &score.to_string(), &FULL.to_string()];
            // Translators: how well the player knows a country, then the score and the highest one:
            // "Learning, 6 of 10".
            trf("{}, {} of {}", &parts.map(String::as_str))
        }
        Some(level) => step_name(level.step()),
        // Translators: a country that has, for example, no flag of its own to ask about.
        None => tr("No question"),
    }
}

/// Explains the colours, counts the countries of each, and chooses what they are about.
pub struct Panel {
    pub root: gtk::Box,
    topics: adw::ToggleGroup,
    /// In the order of `Step::ALL`.
    labels: Vec<gtk::Label>,
}

impl Panel {
    /// `chosen` is told when the topic changes.
    pub fn new(chosen: impl Fn() + 'static) -> Self {
        // One column for countries that were not asked about, and one for each part of the bar.
        let legend =
            gtk::Box::builder().spacing(12).margin_start(8).margin_end(8).margin_top(8).build();
        let text = || gtk::Label::builder().css_classes(["caption"]).build();
        let labels: Vec<gtk::Label> = Step::ALL.into_iter().map(|_| text()).collect();
        let part = |steps: &'static [Step], labels: &[gtk::Label]| {
            let names = gtk::Box::builder().homogeneous(true).spacing(8).build();
            labels.iter().for_each(|label| names.append(label));
            let part = gtk::Box::new(gtk::Orientation::Vertical, 3);
            part.append(&swatch(steps));
            part.append(&names);
            part
        };
        let (rest, asked) = labels.split_at(1);
        legend.append(&part(&[Step::NotAsked], rest));
        legend.append(&part(&[Step::Practise, Step::Learning, Step::Known], asked));
        let topics =
            adw::ToggleGroup::builder().margin_start(5).margin_end(5).margin_bottom(5).build();
        // Translators: what the colours of the map are about: location, flag or capital.
        let labelled: &gtk::Widget = topics.upcast_ref();
        labelled.update_property(&[gtk::accessible::Property::Label(&tr("Show Progress For"))]);
        for topic in Topic::COUNTRIES {
            topics.add(adw::Toggle::builder().name(topic.id()).label(topic_name(topic)).build());
        }
        topics.connect_active_name_notify(move |_| chosen());
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .halign(gtk::Align::Start)
            .valign(gtk::Align::End)
            .margin_start(12)
            .margin_bottom(12)
            .visible(false)
            .css_classes(["over-map"])
            .build();
        root.append(&legend);
        root.append(&topics);
        Self { root, topics, labels }
    }

    pub fn topic(&self) -> Topic {
        let chosen = self.topics.active_name().and_then(|id| Topic::from_id(&id));
        chosen.unwrap_or(Topic::Location)
    }

    /// Counts the countries of each step, except those without a question. Without levels, there is nothing
    /// to explain.
    pub fn show(&self, levels: Option<&[Option<Level>]>) {
        self.root.set_visible(levels.is_some());
        for (step, label) in Step::ALL.into_iter().zip(&self.labels) {
            let asked = levels.unwrap_or_default().iter().flatten();
            let count = asked.filter(|level| level.step() == step).count();
            label.set_label(&format!("{} {count}", step_name(step)));
        }
    }

    #[cfg(test)]
    pub fn choose(&self, topic: Topic) {
        self.topics.set_active_name(Some(topic.id()));
    }

    /// The numbers that are shown.
    #[cfg(test)]
    pub fn counts(&self) -> Vec<usize> {
        let count = |label: &gtk::Label| label.label().rsplit(' ').next()?.parse().ok();
        self.labels.iter().filter_map(count).collect()
    }
}

/// Has the same colours as countries on the map: as much room for each step, with a stripe for every level.
fn swatch(steps: &'static [Step]) -> gtk::DrawingArea {
    let swatch = gtk::DrawingArea::builder()
        .content_width(36)
        .content_height(12)
        .css_classes(["swatch", "step"])
        .overflow(gtk::Overflow::Hidden)
        .build();
    swatch.set_draw_func(move |swatch, cairo, width, height| {
        let theme = Theme::of(swatch);
        let part = f64::from(width) / steps.len() as f64;
        for (step, start) in steps.iter().zip(0..) {
            let levels = step.levels();
            let stripe = part / levels.len() as f64;
            for (i, level) in levels.into_iter().enumerate() {
                let color = theme.level(level);
                cairo.set_source_rgb(color.0.into(), color.1.into(), color.2.into());
                let x = f64::from(start) * part + i as f64 * stripe;
                cairo.rectangle(x, 0.0, stripe, height.into());
                if let Err(error) = cairo.fill() {
                    glib::g_warning!("ecumene", "cannot draw the legend: {error}");
                }
            }
        }
    });
    let redraw = glib::clone!(
        #[weak]
        swatch,
        move |_: &adw::StyleManager| swatch.queue_draw()
    );
    adw::StyleManager::default().connect_dark_notify(redraw);
    swatch
}

/// The games about the continents of a country, by its key, that have anything to ask.
pub fn offers(
    catalog: &Catalog,
    key: &str,
    topic: Topic,
    list: CountryList,
) -> Vec<(Continent, Setup)> {
    let game = |continent| {
        let continents = vec![continent];
        (continent, Setup { topics: vec![topic], list, continents, ..Ready::World.setup() })
    };
    let continents = Continent::ALL.into_iter().filter(|continent| continent.has(key));
    continents.map(game).filter(|(_, setup)| catalog.available(setup) > 0).collect()
}

/// Tells about a country that was clicked and offers games about its continents.
pub struct Popover {
    pub root: gtk::Popover,
    name: gtk::Label,
    line: gtk::Label,
    buttons: gtk::Box,
    chosen: Rc<dyn Fn(Setup)>,
}

impl Popover {
    /// `parent` is what the map lies in.
    pub fn new(parent: &gtk::Overlay, chosen: impl Fn(Setup) + 'static) -> Self {
        let name = gtk::Label::builder().wrap(true).css_classes(["heading"]).build();
        let line = gtk::Label::builder().wrap(true).css_classes(["caption"]).build();
        let buttons = gtk::Box::new(gtk::Orientation::Vertical, 6);
        buttons.set_margin_top(6);
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(6)
            .margin_end(6)
            .build();
        content.append(&name);
        content.append(&line);
        content.append(&buttons);
        let root = gtk::Popover::builder().child(&content).build();
        root.set_parent(parent);
        Self { root, name, line, buttons, chosen: Rc::new(chosen) }
    }

    /// Points at a place on the map.
    pub fn present(
        &self,
        (x, y): (f32, f32),
        name: &str,
        topic: Topic,
        level: Option<Level>,
        offers: Vec<(Continent, Setup)>,
    ) {
        self.name.set_label(name);
        // Translators: what the player is asked about, then how well they know it: "Flag: Learning, 6 of 10".
        self.line.set_label(&trf("{}: {}", &[&topic_name(topic), &level_text(level)]));
        while let Some(button) = self.buttons.first_child() {
            self.buttons.remove(&button);
        }
        self.buttons.set_visible(!offers.is_empty());
        for (continent, setup) in offers {
            // Translators: starts a game about a continent.
            let label = trf("Play {}", &[&continent_name(continent)]);
            let button = gtk::Button::with_label(&label);
            let (root, chosen) = (self.root.downgrade(), self.chosen.clone());
            button.connect_clicked(move |_| {
                if let Some(root) = root.upgrade() {
                    root.popdown();
                }
                chosen(setup.clone());
            });
            self.buttons.append(&button);
        }
        self.root.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        self.root.popup();
    }

    #[cfg(test)]
    fn buttons(&self) -> Vec<gtk::Button> {
        let children =
            std::iter::successors(self.buttons.first_child(), |child| child.next_sibling());
        children.filter_map(|child| child.downcast().ok()).collect()
    }

    #[cfg(test)]
    pub fn text(&self) -> Vec<String> {
        let games = self.buttons().into_iter().filter_map(|button| button.label());
        [self.name.label(), self.line.label()].into_iter().chain(games).map(Into::into).collect()
    }

    #[cfg(test)]
    pub fn play(&self, number: usize) {
        self.buttons()[number].emit_clicked();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_score_is_told() {
        assert_eq!(level_text(Some(Level::Asked(6))), "Learning, 6 of 10");
        assert_eq!(level_text(Some(Level::Asked(0))), "Practise, 0 of 10");
        assert_eq!(level_text(Some(Level::Asked(10))), "Known, 10 of 10");
        assert_eq!(
            [level_text(Some(Level::NotAsked)), level_text(None)],
            ["Not asked", "No question"]
        );
    }

    #[gtk::test]
    #[ignore = "needs a display"]
    fn asked_countries_share_one_bar() {
        adw::init().unwrap();
        let panel = Panel::new(|| ());
        let asked =
            |scores: &[u8]| scores.iter().map(|s| Some(Level::Asked(*s))).collect::<Vec<_>>();
        let levels = [asked(&[0, 6, 6, 10, 10, 10]), vec![None, Some(Level::NotAsked)]].concat();
        panel.show(Some(&levels));
        assert_eq!(panel.counts(), [1, 1, 2, 3], "in the order of the steps");
        fn drawings(of: &gtk::Widget) -> usize {
            let children = std::iter::successors(of.first_child(), |child| child.next_sibling());
            usize::from(of.is::<gtk::DrawingArea>()) + children.map(|c| drawings(&c)).sum::<usize>()
        }
        assert_eq!(drawings(panel.root.upcast_ref()), 2, "not asked, and one bar");
    }

    #[test]
    fn a_country_offers_its_continents() {
        let world = atlas_core::format::decode(&crate::store::bundled()).unwrap();
        let catalog = Catalog::new(&world);
        let of = |key: &str, topic| offers(&catalog, key, topic, CountryList::Iso);
        let europe = (
            Continent::Europe,
            Setup { continents: vec![Continent::Europe], ..Ready::World.setup() },
        );
        assert_eq!(of("FRA", Topic::Location), [europe]);
        let russia = of("RUS", Topic::Flag);
        let continents: Vec<Continent> = russia.iter().map(|(c, _)| *c).collect();
        assert_eq!(continents, [Continent::Asia, Continent::Europe]);
        assert!(russia.iter().all(|(c, s)| s.topics == [Topic::Flag] && s.continents == [*c]));
        let none = offers(&catalog, "ATA", Topic::Capital, CountryList::UnMembers);
        assert!(none.is_empty(), "there is nothing to ask");
        let members = offers(&catalog, "FRA", Topic::Location, CountryList::UnMembers);
        assert_eq!(members[0].1.list, CountryList::UnMembers);
    }
}
