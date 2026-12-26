//! What a game shows around the map: the choice of continents, the question and the result.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use atlas_core::continents::{Continent, places_in};
use atlas_core::game::Prompt;
use atlas_core::lists::CountryList;
use atlas_core::setup::{Catalog, Setup, Topic};
use gtk::{gio, glib, pango};

use crate::i18n::{tr, trf};
use crate::map::input::double_click_time;
use crate::settings;
use crate::store::Atlas;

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

/// The game that the menu offers.
pub fn find_places(list: CountryList, continents: &[Continent]) -> Setup {
    Setup {
        topics: vec![Topic::Location],
        list,
        continents: continents.to_vec(),
        limit: None,
        gray_out: true,
    }
}

/// Asks which continents to play with, starting from those of the last game.
pub fn choose(
    parent: &impl IsA<gtk::Widget>,
    atlas: &Atlas,
    settings: &gio::Settings,
    start: impl Fn(Vec<Continent>) + 'static,
) {
    let (world, countries) = (&atlas.world, atlas.list);
    let last = settings::continents(settings);
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    let checks = Continent::ALL.map(|continent| {
        // The chosen list of countries may leave none.
        let count = places_in(world, &[continent]).len();
        let check = gtk::CheckButton::builder()
            .active(count > 0 && last.contains(&continent))
            .valign(gtk::Align::Center)
            .build();
        let row = adw::ActionRow::builder()
            .title(name(continent))
            .subtitle(trf("{} places", &[&count.to_string()]))
            .activatable_widget(&check)
            .sensitive(count > 0)
            .build();
        row.add_prefix(&check);
        list.append(&row);
        (continent, check)
    });
    let chosen = {
        let checks = checks.clone();
        move || -> Vec<Continent> {
            checks.iter().filter(|(_, check)| check.is_active()).map(|(c, _)| *c).collect()
        }
    };
    // Every count and score that may be needed, so that the world need not be kept.
    let homes: Vec<Vec<Continent>> = world
        .places
        .iter()
        .map(|p| Continent::ALL.into_iter().filter(|c| c.has(&p.key)).collect())
        .collect();
    let catalog = Catalog::new(world);
    let summary = gtk::Label::builder().css_classes(["dimmed", "numeric"]).build();
    let button = gtk::Button::builder()
        .label(tr("_Start"))
        .use_underline(true)
        .halign(gtk::Align::Center)
        .css_classes(["pill", "suggested-action"])
        .build();
    let update = glib::clone!(
        #[weak]
        summary,
        #[weak]
        button,
        #[strong]
        settings,
        #[strong]
        chosen,
        move || {
            let chosen = chosen();
            let count = homes.iter().filter(|h| h.iter().any(|c| chosen.contains(c))).count();
            let best = settings::best(&settings, &catalog.key(&find_places(countries, &chosen)));
            let mut text = trf("{} places", &[&count.to_string()]);
            if best > 0 {
                text = format!("{text} · {}", trf("Best: {}", &[&best.to_string()]));
            }
            if chosen.is_empty() {
                text = tr("Choose at least one continent");
            }
            summary.set_label(&text);
            button.set_sensitive(!chosen.is_empty());
        }
    );
    update();
    let update = Rc::new(update);
    for (_, check) in &checks {
        let update = update.clone();
        check.connect_toggled(move |_| update());
    }

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .margin_top(6)
        .margin_bottom(24)
        .margin_start(18)
        .margin_end(18)
        .build();
    let rules = tr("Find each place on the map. The first mistake ends the game.");
    content.append(&gtk::Label::builder().label(rules).wrap(true).build());
    content.append(&list);
    content.append(&summary);
    content.append(&button);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .child(&content)
        .build();
    let view = adw::ToolbarView::builder().content(&scroll).build();
    view.add_top_bar(&adw::HeaderBar::new());
    let dialog = adw::Dialog::builder()
        .title(tr("Find Places"))
        .content_width(400)
        .child(&view)
        .default_widget(&button)
        .build();
    button.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        #[strong]
        settings,
        move |_| {
            let chosen = chosen();
            settings::set_continents(&settings, &chosen);
            dialog.close();
            start(chosen);
        }
    ));
    dialog.present(Some(parent));
}

/// The top bar during a game.
pub struct Bar {
    pub root: adw::HeaderBar,
    pub quit: gtk::Button,
    question: gtk::Label,
    count: gtk::Label,
}

impl Bar {
    pub fn new() -> Self {
        let quit = gtk::Button::builder()
            .label(tr("_Quit"))
            .use_underline(true)
            .valign(gtk::Align::Center)
            .build();
        // Wraps, because a name that is cut off cannot be looked for.
        let question = gtk::Label::builder()
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .natural_wrap_mode(gtk::NaturalWrapMode::None)
            .justify(gtk::Justification::Center)
            .css_classes(["heading"])
            .build();
        let count = gtk::Label::builder().css_classes(["numeric", "dimmed"]).build();
        let root = adw::HeaderBar::builder().title_widget(&question).visible(false).build();
        root.pack_start(&quit);
        root.pack_end(&count);
        Self { root, quit, question, count }
    }

    pub fn ask(&self, prompt: &Prompt) {
        let text = match prompt {
            // Translators: {} is a place that the player has to click on the map.
            Prompt::Name(name) => trf("Find: {}", &[name]),
            // Translators: {} is a city. The player has to click its country on the map.
            Prompt::Capital(city) => trf("Capital: {}", &[city]),
            Prompt::Flag(_) => tr("Flag"),
        };
        self.question.set_label(&text);
    }

    pub fn over(&self) {
        self.question.set_label(&tr("Game over"));
    }

    pub fn count(&self, found: usize, total: usize) {
        self.count.set_label(&format!("{found}/{total}"));
    }
}

/// How a game went.
pub struct Ending {
    /// The place that was clicked and the one that was asked for, unless everything was found.
    pub mistake: Option<(String, String)>,
    pub score: usize,
    pub total: usize,
    pub best_before: u32,
}

fn result_lines(ending: &Ending) -> Vec<String> {
    let mut lines = match &ending.mistake {
        Some((clicked, answer)) => {
            vec![trf("That was {}", &[clicked]), trf("{} is marked on the map", &[answer])]
        }
        None => vec![tr("You found every place!")],
    };
    let (score, total) = (ending.score.to_string(), ending.total.to_string());
    lines.push(trf("Score: {} of {}", &[&score, &total]));
    if ending.score > ending.best_before as usize {
        lines.push(tr("New best score!"));
    } else if ending.best_before > 0 {
        lines.push(trf("Best: {}", &[&ending.best_before.to_string()]));
    }
    lines
}

/// The result, over the lower part of the map.
pub struct Panel {
    pub root: gtk::Box,
    pub again: gtk::Button,
    pub change: gtk::Button,
    pub close: gtk::Button,
    lines: RefCell<Vec<gtk::Label>>,
    text: gtk::Box,
}

impl Panel {
    pub fn new() -> Self {
        let text = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let button = |label: String, classes: &[&str]| {
            gtk::Button::builder().label(label).use_underline(true).css_classes(classes).build()
        };
        let again = button(tr("_Play Again"), &["suggested-action"]);
        let change = button(tr("_Change Continents"), &[]);
        let close = button(tr("C_lose"), &[]);
        // Two rows, to fit into narrow windows.
        let buttons =
            gtk::Grid::builder().row_spacing(8).column_spacing(8).column_homogeneous(true).build();
        buttons.attach(&again, 0, 0, 2, 1);
        buttons.attach(&change, 0, 1, 1, 1);
        buttons.attach(&close, 1, 1, 1, 1);
        // Margins, because some themes remove padding.
        let inside = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(14)
            .margin_top(14)
            .margin_bottom(14)
            .margin_start(18)
            .margin_end(18)
            .build();
        inside.append(&text);
        inside.append(&buttons);
        let root = gtk::Box::builder()
            .halign(gtk::Align::Center)
            .valign(gtk::Align::End)
            .margin_bottom(18)
            .margin_start(12)
            .margin_end(12)
            .visible(false)
            .css_classes(["result"])
            .build();
        root.append(&inside);
        Self { root, again, change, close, lines: Default::default(), text }
    }

    pub fn show(&self, ending: &Ending) {
        for old in self.lines.take() {
            self.text.remove(&old);
        }
        let lines = result_lines(ending).into_iter().enumerate().map(|(i, line)| {
            let class = if i == 0 { "title-4" } else { "body" };
            let label = gtk::Label::builder()
                .label(line)
                .wrap(true)
                .justify(gtk::Justification::Center)
                .css_classes([class])
                .build();
            self.text.append(&label);
            label
        });
        self.lines.replace(lines.collect());
        self.root.set_visible(true);
        // The second half of a double-click on the map must not press a button that has just appeared.
        self.root.set_can_target(false);
        let wait = Duration::from_millis(double_click_time(&self.root) as u64);
        let root = self.root.downgrade();
        glib::timeout_add_local_once(wait, move || {
            if let Some(root) = root.upgrade() {
                root.set_can_target(true);
            }
        });
        self.again.grab_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(mistake: bool, score: usize, best_before: u32) -> Vec<String> {
        let mistake = mistake.then(|| ("Laos".to_string(), "Mongolia".to_string()));
        result_lines(&Ending { mistake, score, total: 57, best_before })
    }

    #[test]
    fn a_mistake_is_explained() {
        let expected =
            ["That was Laos", "Mongolia is marked on the map", "Score: 12 of 57", "Best: 31"];
        assert_eq!(lines(true, 12, 31), expected);
    }

    #[test]
    fn finding_everything_is_celebrated() {
        let expected = ["You found every place!", "Score: 57 of 57", "New best score!"];
        assert_eq!(lines(false, 57, 31), expected);
    }

    #[test]
    fn only_a_higher_score_is_a_new_best() {
        assert_eq!(lines(true, 32, 31)[3], "New best score!");
        assert_eq!(lines(true, 31, 31)[3], "Best: 31");
        assert_eq!(lines(true, 0, 0).len(), 3, "nothing to say about a best of 0");
    }
}
