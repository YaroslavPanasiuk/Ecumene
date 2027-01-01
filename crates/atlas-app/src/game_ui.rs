//! What a game shows around the map: the question and the result.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use adw::prelude::*;
use atlas_core::game::{Prompt, Question};
use atlas_core::geography::Kind;
use atlas_core::timing::Score;
use gtk::{gdk, glib, pango};

use crate::hover;
use crate::hover_card::flag;
use crate::i18n::{tr, trf};
use crate::map::input::double_click_time;
use crate::pane::GOOD_BORDERS;

/// The height and greatest width of a question's flag, in pixels. Emblems have to be recognised.
const FLAG: (f32, f32) = (120.0, 240.0);
/// The same in narrow windows.
const NARROW_FLAG: (f32, f32) = (72.0, 144.0);
/// For the two flags of a mistake.
const LESSON_FLAG: (f32, f32) = (96.0, 168.0);
/// The same in narrow windows and in the result.
const SMALL_LESSON_FLAG: (f32, f32) = (48.0, 72.0);

/// Of the question, in pixels.
const MAX_WIDTH: i32 = 560;
/// Between the parts and the edge of the window.
const MARGIN: i32 = 12;
/// Where the question is in narrow windows: below the other parts.
const BELOW: i32 = 60;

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

/// What floats over the map during a game: the question, the way out and how it goes.
pub struct Bar {
    pub quit: gtk::Button,
    /// Pops up with the question.
    pub card: adw::Clamp,
    question: gtk::Label,
    /// Instead of the question, if that is a flag.
    flag: gtk::Picture,
    /// Holds `clicked` and `asked` side by side. In narrow windows they are below each other.
    title: gtk::Box,
    /// The place that was clicked by mistake and its flag, if both flags are shown.
    pub clicked: gtk::Box,
    /// The question or its answer, and its flag.
    pub asked: gtk::Box,
    clicked_text: gtk::Label,
    clicked_flag: gtk::Picture,
    /// The year of an old map, so that it is never taken for today's. What the year stands for could give an
    /// answer away.
    year: gtk::Label,
    /// How much of the question's time is left, along the lower edge of the card.
    time_left: gtk::ProgressBar,
    /// Lives, count and stopwatch.
    pub status: gtk::Box,
    lives: gtk::Label,
    count: gtk::Label,
    stopwatch: gtk::Label,
    is_narrow: Cell<bool>,
    has_flags: Cell<bool>,
}

impl Bar {
    pub fn new() -> Self {
        let quit = gtk::Button::builder()
            .label(tr("_Quit"))
            .use_underline(true)
            .halign(gtk::Align::Start)
            .valign(gtk::Align::Start)
            .margin_top(MARGIN)
            .margin_start(MARGIN)
            .css_classes(["over-map"])
            .build();
        // Wraps, because a name that is cut off cannot be looked for.
        let text = || {
            gtk::Label::builder()
                .wrap(true)
                .wrap_mode(pango::WrapMode::WordChar)
                .natural_wrap_mode(gtk::NaturalWrapMode::None)
                .justify(gtk::Justification::Center)
                .css_classes(["heading"])
                .build()
        };
        let (question, clicked_text) = (text(), text());
        let number = || gtk::Label::builder().css_classes(["numeric"]).build();
        let (lives, count, stopwatch) = (number(), number(), number());

        // Margins, because the themes of some users take the padding from everything.
        let numbers = gtk::Box::builder()
            .spacing(14)
            .margin_top(10)
            .margin_bottom(10)
            .margin_start(16)
            .margin_end(16)
            .build();
        [&lives, &count, &stopwatch].into_iter().for_each(|label| numbers.append(label));
        let status = gtk::Box::builder()
            .halign(gtk::Align::End)
            .valign(gtk::Align::Start)
            .margin_top(MARGIN)
            .margin_end(MARGIN)
            .can_target(false)
            .css_classes(["over-map"])
            .build();
        status.append(&numbers);
        let time_left =
            gtk::ProgressBar::builder().css_classes(["time-left"]).visible(false).build();
        // Translators: said of the bar that shows how much time there is for a question.
        time_left.update_property(&[gtk::accessible::Property::Label(&tr("Time left"))]);
        let picture = || {
            gtk::Picture::builder()
                .can_shrink(false)
                .halign(gtk::Align::Center)
                .valign(gtk::Align::Center)
                // Translators: said instead of a flag, whose country the player has to find.
                .alternative_text(tr("Flag"))
                .css_classes(["question-flag"])
                .build()
        };
        let (flag, clicked_flag) = (picture(), picture());
        flag.set_visible(false);
        let pair = |text: &gtk::Label, flag: &gtk::Picture| {
            let pair = gtk::Box::builder().halign(gtk::Align::Center).build();
            pair.append(text);
            // A picture asks for more height than it needs if it can have more width, but not in here.
            let frame = gtk::Box::builder()
                .halign(gtk::Align::Center)
                .valign(gtk::Align::Center)
                // In the middle of the room for higher flags, or of what is left below the text.
                .vexpand(true)
                .build();
            frame.append(flag);
            flag.bind_property("visible", &frame, "visible").sync_create().build();
            pair.append(&frame);
            pair
        };
        let clicked = pair(&clicked_text, &clicked_flag);
        clicked.set_visible(false);
        let title = gtk::Box::builder()
            .halign(gtk::Align::Center)
            .margin_top(10)
            .margin_start(16)
            .margin_end(16)
            .build();
        title.append(&clicked);
        let asked = pair(&question, &flag);
        title.append(&asked);
        let year = gtk::Label::builder().css_classes(["caption", "dimmed"]).margin_top(4).build();
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["over-map"])
            .overflow(gtk::Overflow::Hidden)
            .build();
        content.append(&title);
        content.append(&year);
        // Below everything, with or without the bar.
        let end = gtk::Box::builder().height_request(10).build();
        content.append(&end);
        content.append(&time_left);
        let card = adw::Clamp::builder()
            .child(&content)
            .maximum_size(MAX_WIDTH)
            .tightening_threshold(MAX_WIDTH)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Start)
            .margin_start(MARGIN)
            .margin_end(MARGIN)
            .can_target(false)
            .build();
        let this = Self {
            quit,
            card,
            question,
            flag,
            title,
            clicked,
            asked,
            clicked_text,
            clicked_flag,
            year,
            time_left,
            status,
            lives,
            count,
            stopwatch,
            is_narrow: Default::default(),
            has_flags: Default::default(),
        };
        this.set_narrow(false);
        this.set_visible(false);
        this
    }

    pub fn set_visible(&self, is_visible: bool) {
        self.quit.set_visible(is_visible);
        self.card.set_visible(is_visible);
        self.status.set_visible(is_visible);
    }

    /// Flags take their size from this when they are shown the next time.
    pub fn set_narrow(&self, is_narrow: bool) {
        use gtk::Orientation::{Horizontal, Vertical};
        self.is_narrow.set(is_narrow);
        self.card.set_margin_top(if is_narrow { BELOW } else { MARGIN });
        self.title.set_orientation(if is_narrow { Vertical } else { Horizontal });
        self.title.set_spacing(if is_narrow { 8 } else { 36 });
        for pair in [&self.clicked, &self.asked] {
            pair.set_orientation(if is_narrow { Horizontal } else { Vertical });
            pair.set_spacing(if is_narrow { 12 } else { 8 });
        }
        self.make_room();
    }

    fn flag_room(&self) -> (f32, f32) {
        if self.is_narrow.get() { NARROW_FLAG } else { FLAG }
    }

    /// The card is as high for a wide flag as for others, but no higher than its text without one.
    fn make_room(&self) {
        self.reserve(self.flag.get_visible());
    }

    fn reserve(&self, for_flag: bool) {
        self.title.set_height_request(if for_flag { self.flag_room().0 as i32 } else { -1 });
    }

    /// Makes room for the time from the start, so that the question does not move later.
    pub fn begin(&self, has_flags: bool, has_limit: bool, has_lives: bool, year: Option<i32>) {
        self.time_left.set_visible(has_limit);
        self.lives.set_visible(has_lives);
        self.has_flags.set(has_flags);
        let text = year.map(|shown| match shown < GOOD_BORDERS {
            true => format!("{} · {}", hover::year(shown), tr("Borders are estimates")),
            false => hover::year(shown),
        });
        self.year.set_visible(text.is_some());
        self.year.set_label(&text.unwrap_or_default());
    }

    /// How much of the upper edge of a map lies under this, if a question is shown. If the game has flags,
    /// there is room for one, so that the map does not move between the questions.
    pub fn height(&self, width: i32) -> i32 {
        self.reserve(self.has_flags.get());
        let width = width.min(MAX_WIDTH + 2 * MARGIN);
        let height = self.card.measure(gtk::Orientation::Vertical, width).1;
        self.make_room();
        height
    }

    /// `name` is that of the place, in case its flag cannot be shown.
    pub fn ask(&self, question: &Question, name: &str) {
        let picture = match &question.prompt {
            Prompt::Flag(png) => {
                let (height, width) = self.flag_room();
                flag(png, height, width)
            }
            _ => None,
        };
        self.clicked.set_visible(false);
        self.flag.set_paintable(picture.as_ref());
        self.flag.set_visible(picture.is_some());
        self.make_room();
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

    /// Makes room for the result, which tells everything that this does.
    pub fn over(&self) {
        self.set_visible(false);
    }

    /// Explains a mistake instead of asking.
    pub fn teach(&self, mistake: &Mistake) {
        let Some((clicked, answer)) = lesson_parts(mistake) else {
            return self.tell(&lesson_text(mistake), mistake.flag.as_ref());
        };
        self.tell(&answer, mistake.flag.as_ref());
        self.clicked_text.set_label(&clicked);
        self.clicked_flag.set_paintable(mistake.clicked_flag.as_ref());
        self.clicked.set_visible(true);
    }

    /// Shows a text instead of the question, and a flag if the text is about one.
    fn tell(&self, text: &str, flag: Option<&gdk::Paintable>) {
        self.clicked.set_visible(false);
        self.flag.set_paintable(flag);
        self.flag.set_visible(flag.is_some());
        self.make_room();
        self.question.set_visible(true);
        self.question.set_label(text);
    }

    /// Nothing is left if lives are unlimited.
    pub fn lives(&self, left: Option<u32>) {
        let left = left.map(|left| left.to_string());
        self.lives.set_label(&format!("♥ {}", left.as_deref().unwrap_or("∞")));
        let spoken = match left {
            // Translators: how many lives the player has left, for screen readers.
            Some(left) => trf("Lives: {}", &[&left]),
            None => tr("Unlimited lives"),
        };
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

    /// Whether flags in the explanation of a mistake have to be small.
    pub fn is_narrow(&self) -> bool {
        self.is_narrow.get()
    }

    #[cfg(test)]
    pub fn year_text(&self) -> String {
        if self.year.is_visible() { self.year.label().into() } else { String::new() }
    }

    /// Where the card and the flag of the question are.
    #[cfg(test)]
    pub fn flag_bounds(&self, of: &impl IsA<gtk::Widget>) -> [gtk::graphene::Rect; 2] {
        [self.card.compute_bounds(of).unwrap(), self.flag.compute_bounds(of).unwrap()]
    }

    #[cfg(test)]
    pub fn flag_size(&self) -> (i32, i32) {
        let flag = self.flag.paintable().unwrap();
        (flag.intrinsic_width(), flag.intrinsic_height())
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
fn lesson_text(mistake: &Mistake) -> String {
    let answer = mistake.answer.as_str();
    match (mistake.clicked.as_deref(), &mistake.flag) {
        // Translators: the place that was clicked by mistake, then the right one.
        (Some(clicked), None) => trf("That was {}. {} is marked on the map", &[clicked, answer]),
        (None, None) => trf("Time's up. {} is marked on the map", &[answer]),
        // Translators: the place that was clicked by mistake, then the one whose flag is shown.
        (Some(clicked), Some(_)) => trf("That was {}. {} has this flag", &[clicked, answer]),
        (None, Some(_)) => trf("Time's up. {} has this flag", &[answer]),
    }
}

/// The same in two texts, one for each flag. Nothing unless there are both.
fn lesson_parts(mistake: &Mistake) -> Option<(String, String)> {
    mistake.clicked_flag.as_ref().and(mistake.flag.as_ref())?;
    Some((mistake_text(mistake.clicked.as_deref()), answer_text(mistake)))
}

/// What a place is called in the explanation of a mistake: with its capital if that was asked for.
pub fn lesson_name(name: &str, capital: Option<&str>) -> String {
    match capital {
        // Translators: a capital and its country, such as "Paris (France)".
        Some(capital) if capital != name => trf("{} ({})", &[capital, name]),
        _ => name.into(),
    }
}

/// A question that was not answered.
pub struct Mistake {
    /// Nothing if time ran out.
    clicked: Option<String>,
    /// That of the clicked place, if there is also the right one and it can be shown.
    clicked_flag: Option<gdk::Paintable>,
    answer: String,
    /// The right one, if a flag was asked for and can be shown.
    flag: Option<gdk::Paintable>,
}

impl Mistake {
    /// Takes the name and the PNG flag of what was clicked. The flag only matters if one was asked for.
    pub fn new(
        clicked: Option<(String, Option<&[u8]>)>,
        answer: String,
        prompt: &Prompt,
        is_large: bool,
    ) -> Self {
        let (height, width) = if is_large { LESSON_FLAG } else { SMALL_LESSON_FLAG };
        let picture = |png: &[u8]| flag(png, height, width);
        let flag = match prompt {
            Prompt::Flag(png) => picture(png),
            _ => None,
        };
        let (clicked, clicked_png) = clicked.unzip();
        let clicked_flag = flag.as_ref().and(clicked_png.flatten()).and_then(picture);
        Self { clicked, clicked_flag, answer, flag }
    }
}

/// How a game went.
pub struct Ending {
    /// Nothing if the last question was answered.
    pub mistake: Option<Mistake>,
    /// Whether every question was asked before the lives were lost.
    pub reached_end: bool,
    pub score: Score,
    pub total: usize,
    /// Nothing for games without a best score.
    pub best_before: Option<Score>,
    /// How many questions were never missed, for games that repeat those that were.
    pub first_time: Option<usize>,
}

/// What was asked for. If this speaks of a flag, that is shown below.
fn answer_text(mistake: &Mistake) -> String {
    match mistake.flag {
        Some(_) => trf("{} has this flag", &[&mistake.answer]),
        None => trf("{} is marked on the map", &[&mistake.answer]),
    }
}

fn result_lines(ending: &Ending) -> Vec<String> {
    let score = ending.score;
    let mut lines = vec![];
    if score.points as usize == ending.total {
        lines.push(tr("You answered everything!"));
    } else if ending.reached_end {
        lines.push(tr("You reached the end"));
    }
    if let Some(mistake) = &ending.mistake {
        lines.push(mistake_text(mistake.clicked.as_deref()));
        lines.push(answer_text(mistake));
    }
    let total = ending.total.to_string();
    let mut line = match ending.first_time {
        // Translators: how many questions the player answered without a mistake, and how many there were.
        Some(right) => trf("{} of {} right first time", &[&right.to_string(), &total]),
        None => trf("Score: {} of {}", &[&score.points.to_string(), &total]),
    };
    if score.points == 0 {
        lines.push(line);
        return lines;
    }
    if let Some(millis) = score.millis {
        line = format!("{line} · {}", time_text(millis_time(millis)));
    }
    lines.push(line);
    let Some(best) = ending.best_before else { return lines };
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
    /// That of the clicked place and the right one, each below the line that speaks of it. The clamps keep
    /// them from growing as wide as the text.
    flags: [(gtk::Picture, adw::Clamp); 2],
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
        let flags = [(); 2].map(|()| {
            let flag = gtk::Picture::builder()
                .can_shrink(false)
                .alternative_text(tr("Flag"))
                .css_classes(["question-flag"])
                .build();
            // Closer to its own line than to the next one.
            let size = adw::Clamp::builder().child(&flag).margin_bottom(10).visible(false).build();
            text.append(&size);
            (flag, size)
        });
        inside.append(&text);
        inside.append(&buttons);
        let root = gtk::Box::builder()
            .halign(gtk::Align::Center)
            .valign(gtk::Align::End)
            .margin_bottom(18)
            .margin_start(12)
            .margin_end(12)
            .visible(false)
            .css_classes(["over-map"])
            .build();
        root.append(&inside);
        Self { root, again, change, close, flags, lines: Default::default(), text }
    }

    pub fn show(&self, ending: &Ending) {
        let mistake = ending.mistake.as_ref();
        let clicked = mistake
            .and_then(|m| Some((m.clicked_flag.as_ref()?, mistake_text(m.clicked.as_deref()))));
        let right = mistake.and_then(|m| Some((m.flag.as_ref()?, answer_text(m))));
        let about_flags = [clicked, right].map(|about| about.unzip());
        for ((picture, size), (flag, _)) in self.flags.iter().zip(&about_flags) {
            picture.set_paintable(*flag);
            size.set_visible(flag.is_some());
            if let Some(flag) = flag {
                size.set_maximum_size(flag.intrinsic_width());
                size.set_tightening_threshold(flag.intrinsic_width());
            }
        }
        for old in self.lines.take() {
            self.text.remove(&old);
        }
        let lines = result_lines(ending).into_iter().enumerate().map(|(i, line)| {
            let about = about_flags.iter().position(|(_, about)| about.as_ref() == Some(&line));
            let class = if i == 0 { "title-4" } else { "body" };
            let label = gtk::Label::builder()
                .label(line)
                .wrap(true)
                .justify(gtk::Justification::Center)
                .css_classes([class])
                .build();
            self.text.append(&label);
            if let Some(at) = about {
                self.text.reorder_child_after(&self.flags[at].1, Some(&label));
            }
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
        let best_before = Some(Score::default());
        Ending {
            mistake: None,
            reached_end: false,
            score,
            total: 57,
            best_before,
            first_time: None,
        }
    }

    fn after(clicked: Option<&str>, score: Score) -> Ending {
        Ending { mistake: Some(mistake(clicked, "Mongolia")), ..ending(score) }
    }

    fn mistake(clicked: Option<&str>, answer: &str) -> Mistake {
        Mistake {
            clicked: clicked.map(String::from),
            clicked_flag: None,
            answer: answer.into(),
            flag: None,
        }
    }

    fn with_flag(mistake: Mistake) -> Mistake {
        Mistake { flag: Some(gdk::Paintable::new_empty(3, 2)), ..mistake }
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
        let ending =
            Ending { best_before: Some(of(31, 242_000)), ..after(Some("Laos"), of(12, 65_000)) };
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
        let text = lesson_text(&mistake(Some("Mongolia"), "Kazakhstan"));
        assert_eq!(text, "That was Mongolia. Kazakhstan is marked on the map");
        let text = lesson_text(&mistake(None, "Kazakhstan"));
        assert_eq!(text, "Time's up. Kazakhstan is marked on the map");
    }

    #[test]
    fn a_lesson_about_a_flag_shows_it() {
        let text = lesson_text(&with_flag(mistake(Some("Laos"), "Mongolia")));
        assert_eq!(text, "That was Laos. Mongolia has this flag");
        let text = lesson_text(&with_flag(mistake(None, "Mongolia")));
        assert_eq!(text, "Time's up. Mongolia has this flag");
        let shown = Some(with_flag(mistake(Some("Laos"), "Mongolia")));
        let lines = result_lines(&Ending { mistake: shown, ..ending(of(0, 0)) });
        assert_eq!(lines, ["That was Laos", "Mongolia has this flag", "Score: 0 of 57"]);
    }

    #[test]
    fn a_lesson_can_show_both_flags() {
        let one = with_flag(mistake(Some("Laos"), "Mongolia"));
        assert_eq!(lesson_parts(&one), None);
        assert_eq!(lesson_parts(&with_flag(mistake(None, "Mongolia"))), None);
        assert_eq!(lesson_parts(&mistake(Some("Laos"), "Mongolia")), None);
        let both = Mistake { clicked_flag: Some(gdk::Paintable::new_empty(3, 2)), ..one };
        let parts = lesson_parts(&both).unwrap();
        assert_eq!(parts, ("That was Laos".into(), "Mongolia has this flag".into()));
    }

    #[test]
    fn a_lesson_about_a_capital_names_it() {
        assert_eq!(lesson_name("Mongolia", Some("Ulaanbaatar")), "Ulaanbaatar (Mongolia)");
        assert_eq!(lesson_name("Singapore", Some("Singapore")), "Singapore");
        assert_eq!(lesson_name("Mongolia", None), "Mongolia");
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
        let ending = Ending {
            reached_end: true,
            best_before: Some(of(31, 242_000)),
            ..ending(of(57, 222_000))
        };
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
        let last = |score, best| {
            let best_before = Some(best);
            result_lines(&Ending { best_before, ..ending(score) }).last().cloned().unwrap()
        };
        assert_eq!(last(of(31, 8000), of(31, 9000)), "New best time!");
        assert_eq!(last(of(31, 8000), Score { points: 31, millis: None }), "New best time!");
        assert_eq!(last(of(31, 9000), of(31, 8000)), "Best: 31 in 0:08");
        assert_eq!(last(of(32, 9000), of(31, 8000)), "New best score!");
    }

    #[test]
    fn a_game_that_repeats_tells_what_was_known() {
        let practice = Ending {
            reached_end: true,
            best_before: None,
            first_time: Some(42),
            ..ending(of(57, 222_000))
        };
        let expected = ["You answered everything!", "42 of 57 right first time · 3:42"];
        assert_eq!(result_lines(&practice), expected);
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
