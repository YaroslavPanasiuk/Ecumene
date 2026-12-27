//! The games beside the map in Learn.

use adw::prelude::*;
use atlas_core::progress::Progress;
use atlas_core::ready::Ready;
use atlas_core::setup::{Catalog, Pick, Setup};
use gtk::gio;
use std::rc::Rc;

use crate::game_menu::{continent_name, pick_name, rules, topic_name};
use crate::game_ui::score_text;
use crate::hover::year;
use crate::i18n::{tr, trf};
use crate::settings;
use crate::store::Catalogs;

/// What can be played from here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Ready(Ready),
    /// The same as last time.
    Last,
    /// Asks for everything.
    Custom,
}

/// In the order of the pane, with a gap between groups.
const GROUPS: [&[Choice]; 3] = [
    &[Choice::Ready(Ready::Mistakes), Choice::Last],
    &[
        Choice::Ready(Ready::Europe),
        Choice::Ready(Ready::World),
        Choice::Ready(Ready::Flags),
        Choice::Ready(Ready::Capitals),
    ],
    &[Choice::Custom],
];

fn title(choice: Choice) -> String {
    match choice {
        // Translators: starts a game that asks what the player got wrong before.
        Choice::Ready(Ready::Mistakes) => tr("Practise Mistakes"),
        // Translators: starts a new game with the same choices as last time.
        Choice::Last => tr("Play Last Game Again"),
        // Translators: a game about where the countries are.
        Choice::Ready(Ready::Europe) => tr("Countries of Europe"),
        // Translators: a game about where the countries are.
        Choice::Ready(Ready::World) => tr("Countries of the World"),
        // Translators: a game about the flags of all countries.
        Choice::Ready(Ready::Flags) => tr("Flags"),
        // Translators: a game about the capitals of all countries.
        Choice::Ready(Ready::Capitals) => tr("Capitals"),
        // Translators: opens a window with all choices for a game.
        Choice::Custom => tr("Custom Game…"),
    }
}

/// Sums a game up, such as "Flag · Europe · 3 lives".
fn describe(catalog: &Catalog, setup: &Setup) -> String {
    let setup = &catalog.effective(setup);
    let topics: Vec<String> = setup.topics.iter().map(|topic| topic_name(*topic)).collect();
    let mut parts = vec![topics.join(", ")];
    parts.extend(setup.year.map(year));
    if setup.has_continents() {
        let is_world = setup.continents.len() == atlas_core::continents::Continent::ALL.len();
        let names = setup.continents.iter().map(|c| continent_name(*c)).collect::<Vec<_>>();
        parts.push(if is_world { tr("World") } else { names.join(", ") });
    }
    if setup.pick != Pick::Random {
        parts.push(pick_name(setup.pick));
    }
    parts.extend(rules(setup));
    parts.join(" · ")
}

pub struct Games {
    pub root: gtk::ScrolledWindow,
    /// Only there where the games cover the map.
    pub close: gtk::Button,
    rows: Vec<(Choice, adw::ActionRow)>,
    groups: Vec<adw::PreferencesGroup>,
}

impl Games {
    pub fn new(chosen: impl Fn(Choice) + 'static) -> Self {
        let chosen = Rc::new(chosen);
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
            .build();
        content.append(&top);
        let (mut rows, mut groups) = (vec![], vec![]);
        for group in GROUPS {
            let list = adw::PreferencesGroup::new();
            for choice in group {
                let row = adw::ActionRow::builder()
                    .title(title(*choice))
                    .activatable(true)
                    .use_markup(false)
                    .build();
                let (chosen, choice) = (chosen.clone(), *choice);
                row.connect_activated(move |_| chosen(choice));
                list.add(&row);
                rows.push((choice, row));
            }
            content.append(&list);
            groups.push(list);
        }
        let root = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .sensitive(false)
            .child(&content)
            .build();
        Self { root, close, rows, groups }
    }

    /// Shows what there is to play, now that something was played or another world is there.
    pub fn update(&self, catalogs: &Catalogs, settings: &gio::Settings, progress: &Progress) {
        let last =
            settings::last_game(settings).filter(|setup| is_playable(catalogs, setup, progress));
        for (choice, row) in &self.rows {
            let (is_there, subtitle) = match choice {
                Choice::Ready(Ready::Mistakes) => {
                    let count = catalogs.of(None).asked(&Ready::Mistakes.setup(), progress).len();
                    let text = match count {
                        1 => tr("1 question"),
                        _ => trf("{} questions", &[&count.to_string()]),
                    };
                    (count > 0, text)
                }
                Choice::Ready(ready) => {
                    let best = settings::best(settings, &catalogs.of(None).key(&ready.setup()));
                    let text = trf("Best: {}", &[&score_text(best)]);
                    (true, if best.points > 0 { text } else { String::new() })
                }
                Choice::Last => {
                    let text = last.as_ref().map(|last| describe(catalogs.of(last.year), last));
                    (last.is_some(), text.unwrap_or_default())
                }
                Choice::Custom => (true, String::new()),
            };
            row.set_visible(is_there);
            row.set_subtitle(&subtitle);
        }
        // An empty group would leave its frame.
        for (group, choices) in self.groups.iter().zip(GROUPS) {
            let mut rows = self.rows.iter().filter(|(choice, _)| choices.contains(choice));
            group.set_visible(rows.any(|(_, row)| row.get_visible()));
        }
    }

    /// Whether a game can start.
    pub fn set_ready(&self, is_ready: bool) {
        self.root.set_sensitive(is_ready);
    }

    /// Gives the focus to the first game.
    pub fn focus(&self) {
        if let Some((_, row)) = self.rows.iter().find(|(_, row)| row.get_visible()) {
            row.grab_focus();
        }
    }

    #[cfg(test)]
    pub fn row(&self, choice: Choice) -> &adw::ActionRow {
        &self.rows.iter().find(|(c, _)| *c == choice).unwrap().1
    }
}

/// Whether a game has any questions now.
fn is_playable(catalogs: &Catalogs, setup: &Setup, progress: &Progress) -> bool {
    let has_map = setup.year.is_none_or(|year| catalogs.years().contains(&year));
    has_map && !catalogs.of(setup.year).asked(setup, progress).is_empty()
}
