//! What a game shows around the map: the question and the result.

use std::cell::RefCell;
use std::time::Duration;

use adw::prelude::*;
use atlas_core::game::{Prompt, Question};
use atlas_core::geography::Kind;
use atlas_core::timing::Score;
use gtk::{glib, pango};

use crate::hover_card::flag;
use crate::i18n::{tr, trf};
use crate::map::input::double_click_time;

/// In pixels. Emblems have to be recognised.
const FLAG_HEIGHT: f32 = 64.0;

/// The part of a question's time that is left when the bar turns red.
const SHORT: f64 = 0.25;

/// Whole sentences, as a word put into one could not be translated well.
fn feature_text(kind: Kind, name: &str) -> String {
    // Translators: in each of these, {} is a name that the player has to find on the map.
    match kind {
        Kind::Ocean => trf("Find the ocean: {}", &[name]),
        Kind::Sea => trf("Find the sea: {}", &[name]),
        Kind::Gulf => trf("Find the gulf: {}", &[name]),
        Kind::Bay => trf("Find the bay: {}", &[name]),
        Kind::Strait => trf("Find the strait: {}", &[name]),
        Kind::Lake => trf("Find the lake: {}", &[name]),
        Kind::Reservoir => trf("Find the reservoir: {}", &[name]),
        Kind::River => trf("Find the river: {}", &[name]),
        Kind::Peak => trf("Find the peak: {}", &[name]),
        Kind::Range => trf("Find the mountain range: {}", &[name]),
        Kind::Desert => trf("Find the desert: {}", &[name]),
        Kind::Canyon => trf("Find the canyon: {}", &[name]),
        Kind::Waterfall => trf("Find the waterfall: {}", &[name]),
        Kind::Cape => trf("Find the cape: {}", &[name]),
        Kind::Island => trf("Find the island: {}", &[name]),
        Kind::Sight => trf("Find the sight: {}", &[name]),
    }
}

/// The top bar during a game.
pub struct Bar {
    pub root: adw::HeaderBar,
    pub quit: gtk::Button,
    question: gtk::Label,
    /// Instead of the question, if that is a flag.
    flag: gtk::Picture,
    title: gtk::Box,
    /// How much of the question's time is left. A top bar of its own, under the question.
    pub time_left: gtk::ProgressBar,
    /// Lives, count and stopwatch, which are below each other in narrow windows.
    pub status: gtk::Box,
    lives: gtk::Label,
    count: gtk::Label,
    stopwatch: gtk::Label,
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
        let number = || gtk::Label::builder().css_classes(["numeric", "dimmed"]).build();
        let (lives, count, stopwatch) = (number(), number(), number());

        let status = gtk::Box::builder().spacing(12).valign(gtk::Align::Center).build();
        for label in [&lives, &count, &stopwatch] {
            label.set_halign(gtk::Align::End);
            status.append(label);
        }
        let time_left =
            gtk::ProgressBar::builder().css_classes(["time-left"]).visible(false).build();
        // Translators: said of the bar that shows how much time there is for a question.
        time_left.update_property(&[gtk::accessible::Property::Label(&tr("Time left"))]);
        let flag = gtk::Picture::builder()
            .can_shrink(false)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            // Translators: said instead of a flag, whose country the player has to find.
            .alternative_text(tr("Flag"))
            .css_classes(["question-flag"])
            .visible(false)
            .build();
        let title = gtk::Box::builder().halign(gtk::Align::Center).build();
        for child in [question.upcast_ref::<gtk::Widget>(), flag.upcast_ref()] {
            title.append(child);
        }
        let root = adw::HeaderBar::builder().title_widget(&title).visible(false).build();
        root.pack_start(&quit);
        root.pack_end(&status);
        Self { root, quit, question, flag, title, time_left, status, lives, count, stopwatch }
    }

    /// Makes room for flags and for the time from the start, so that the map does not move later.
    pub fn begin(&self, has_flags: bool, has_limit: bool, has_lives: bool) {
        self.time_left.set_visible(has_limit);
        self.lives.set_visible(has_lives);
        self.title.set_height_request(if has_flags { FLAG_HEIGHT as i32 } else { -1 });
    }

    /// `name` is that of the place, in case its flag cannot be shown.
    pub fn ask(&self, question: &Question, name: &str) {
        let picture = match &question.prompt {
            Prompt::Flag(png) => flag(png, FLAG_HEIGHT, 2.0 * FLAG_HEIGHT),
            _ => None,
        };
        self.flag.set_paintable(picture.as_ref());
        self.flag.set_visible(picture.is_some());
        self.question.set_visible(picture.is_none());
        let text = match &question.prompt {
            // Translators: {} is a place that the player has to click on the map.
            Prompt::Name(name) => trf("Find: {}", &[name]),
            // Translators: {} is a city. The player has to click its country on the map.
            Prompt::Capital(city) => trf("Capital: {}", &[city]),
            Prompt::Feature { kind, name } => feature_text(*kind, name),
            Prompt::Flag(_) if picture.is_some() => String::new(),
            Prompt::Flag(_) => {
                glib::g_warning!("ecumene", "the flag of {name} cannot be shown");
                trf("Find: {}", &[name])
            }
        };
        self.question.set_label(&text);
    }

    pub fn over(&self) {
        self.tell(&tr("Game over"));
    }

    /// Shows a text instead of the question.
    pub fn tell(&self, text: &str) {
        self.flag.set_visible(false);
        self.question.set_visible(true);
        self.question.set_label(text);
    }

    pub fn lives(&self, left: u32) {
        let left = left.to_string();
        self.lives.set_label(&format!("♥ {left}"));
        // Translators: how many lives the player has left, for screen readers.
        let spoken = trf("Lives: {}", &[&left]);
        self.lives.update_property(&[gtk::accessible::Property::Label(&spoken)]);
    }

    /// Called on every frame. `left` is the part of the question's time.
    pub fn clock(&self, elapsed: Duration, left: Option<f64>) {
        let text = time_text(elapsed);
        if self.stopwatch.label() != text {
            self.stopwatch.set_label(&text);
        }
        let Some(left) = left else { return };
        self.time_left.set_fraction(left.clamp(0.0, 1.0));
        if left <= SHORT {
            self.time_left.add_css_class("short");
        } else {
            self.time_left.remove_css_class("short");
        }
    }

    pub fn count(&self, found: usize, total: usize) {
        self.count.set_label(&format!("{found}/{total}"));
    }
}

/// Such as 3:42, or 1:02:03 from an hour on. Rounded down.
pub fn time_text(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

/// Such as "55 in 4:10", or "55" without a time.
pub fn score_text(score: Score) -> String {
    let points = score.points.to_string();
    match score.millis {
        // Translators: a score and the time it took, such as "55 in 4:10".
        Some(millis) => trf("{} in {}", &[&points, &time_text(millis_time(millis))]),
        None => points,
    }
}

pub fn millis_time(millis: u32) -> Duration {
    Duration::from_millis(millis.into())
}

/// What went wrong, by what was clicked, if anything was.
fn mistake_text(clicked: Option<&str>) -> String {
    match clicked {
        Some(clicked) => trf("That was {}", &[clicked]),
        None => tr("Time's up"),
    }
}

/// What went wrong and what was asked for, while the map shows both.
pub fn lesson_text(clicked: Option<&str>, answer: &str) -> String {
    match clicked {
        // Translators: the place that was clicked by mistake, then the right one.
        Some(clicked) => trf("That was {}. {} is marked on the map", &[clicked, answer]),
        None => trf("Time's up. {} is marked on the map", &[answer]),
    }
}

/// How a game went.
pub struct Ending {
    /// What was clicked, or nothing if time ran out, and what was asked for. Nothing if the last question was
    /// answered.
    pub mistake: Option<(Option<String>, String)>,
    /// Whether every question was asked before the lives were lost.
    pub reached_end: bool,
    pub score: Score,
    pub total: usize,
    pub best_before: Score,
}

fn result_lines(ending: &Ending) -> Vec<String> {
    let (score, best) = (ending.score, ending.best_before);
    let mut lines = vec![];
    if score.points as usize == ending.total {
        lines.push(tr("You answered everything!"));
    } else if ending.reached_end {
        lines.push(tr("You reached the end"));
    }
    if let Some((clicked, answer)) = &ending.mistake {
        lines.push(mistake_text(clicked.as_deref()));
        lines.push(trf("{} is marked on the map", &[answer]));
    }
    let total = ending.total.to_string();
    let mut line = trf("Score: {} of {}", &[&score.points.to_string(), &total]);
    if score.points == 0 {
        lines.push(line);
        return lines;
    }
    if let Some(millis) = score.millis {
        line = format!("{line} · {}", time_text(millis_time(millis)));
    }
    lines.push(line);
    lines.push(if score.points > best.points {
        tr("New best score!")
    } else if score.beats(best) {
        tr("New best time!")
    } else {
        trf("Best: {}", &[&score_text(best)])
    });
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
        let change = button(tr("_Change Game"), &[]);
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

    fn of(points: u32, millis: u32) -> Score {
        Score { points, millis: Some(millis) }
    }

    /// Nobody has played before.
    fn ending(score: Score) -> Ending {
        let best_before = Score::default();
        Ending { mistake: None, reached_end: false, score, total: 57, best_before }
    }

    fn after(clicked: Option<&str>, score: Score) -> Ending {
        let mistake = Some((clicked.map(String::from), "Mongolia".to_string()));
        Ending { mistake, ..ending(score) }
    }

    #[test]
    fn times_are_in_whole_seconds() {
        let text = |millis| time_text(Duration::from_millis(millis));
        assert_eq!([0, 59_900, 222_000].map(text), ["0:00", "0:59", "3:42"]);
        assert_eq!(text(3_723_000), "1:02:03");
    }

    #[test]
    fn a_score_tells_its_time_if_that_is_known() {
        assert_eq!(score_text(of(55, 250_000)), "55 in 4:10");
        assert_eq!(score_text(Score { points: 55, millis: None }), "55");
    }

    #[test]
    fn a_mistake_is_explained() {
        let ending = Ending { best_before: of(31, 242_000), ..after(Some("Laos"), of(12, 65_000)) };
        let expected = [
            "That was Laos",
            "Mongolia is marked on the map",
            "Score: 12 of 57 · 1:05",
            "Best: 31 in 4:02",
        ];
        assert_eq!(result_lines(&ending), expected);
    }

    #[test]
    fn a_lesson_names_both_places() {
        let text = lesson_text(Some("Mongolia"), "Kazakhstan");
        assert_eq!(text, "That was Mongolia. Kazakhstan is marked on the map");
        let text = lesson_text(None, "Kazakhstan");
        assert_eq!(text, "Time's up. Kazakhstan is marked on the map");
    }

    #[test]
    fn running_out_of_time_is_explained() {
        let expected = [
            "Time's up",
            "Mongolia is marked on the map",
            "Score: 12 of 57 · 1:05",
            "New best score!",
        ];
        assert_eq!(result_lines(&after(None, of(12, 65_000))), expected);
    }

    #[test]
    fn finding_everything_is_celebrated() {
        let ending =
            Ending { reached_end: true, best_before: of(31, 242_000), ..ending(of(57, 222_000)) };
        let expected = ["You answered everything!", "Score: 57 of 57 · 3:42", "New best score!"];
        assert_eq!(result_lines(&ending), expected);
    }

    #[test]
    fn the_end_can_be_reached_with_mistakes() {
        let reached = Ending { reached_end: true, ..ending(of(55, 250_000)) };
        let expected = ["You reached the end", "Score: 55 of 57 · 4:10", "New best score!"];
        assert_eq!(result_lines(&reached), expected);
        let last = Ending { reached_end: true, ..after(Some("Laos"), of(55, 250_000)) };
        let expected = [
            "You reached the end",
            "That was Laos",
            "Mongolia is marked on the map",
            "Score: 55 of 57 · 4:10",
            "New best score!",
        ];
        assert_eq!(result_lines(&last), expected);
    }

    #[test]
    fn a_shorter_time_is_a_new_best() {
        let last = |score, best_before| {
            result_lines(&Ending { best_before, ..ending(score) }).last().cloned().unwrap()
        };
        assert_eq!(last(of(31, 8000), of(31, 9000)), "New best time!");
        assert_eq!(last(of(31, 8000), Score { points: 31, millis: None }), "New best time!");
        assert_eq!(last(of(31, 9000), of(31, 8000)), "Best: 31 in 0:08");
        assert_eq!(last(of(32, 9000), of(31, 8000)), "New best score!");
    }

    #[test]
    fn there_is_little_to_say_about_no_points() {
        let expected = ["That was Laos", "Mongolia is marked on the map", "Score: 0 of 57"];
        assert_eq!(result_lines(&after(Some("Laos"), of(0, 0))), expected);
    }

    #[test]
    fn every_natural_place_is_asked_by_name() {
        use Kind::*;
        let kinds = [
            Ocean, Sea, Gulf, Bay, Strait, Lake, Reservoir, River, Peak, Range, Desert, Canyon,
            Waterfall, Cape, Island, Sight,
        ];
        let mut texts = kinds.map(|kind| feature_text(kind, "Danube"));
        assert_eq!(texts[7], "Find the river: Danube");
        assert!(texts.iter().all(|text| text.ends_with(": Danube")));
        texts.sort_unstable();
        assert!(texts.windows(2).all(|t| t[0] != t[1]), "each kind has a text of its own");
    }
}
