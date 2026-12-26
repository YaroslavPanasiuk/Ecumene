# Game Time and Lives Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Games can limit the time per question and allow mistakes, show a stopwatch, and break ties between equal scores by time.

**Architecture:** `atlas-core` holds the rules: lives in `Game`, and a `Clock` and `Score` in a new `timing.rs` that are told the time from outside. The window drives them with a tick callback on every frame and shows them in the game's top bar. Times are saved beside the scores in a new settings key.

**Tech Stack:** Rust 2024, GTK 4.14, libadwaita 1.7, GSettings, gettext.

**Spec:** `docs/superpowers/specs/2026-12-27-game-time-and-lives-design.md`

## Global Constraints

- `atlas-core` stays free of GTK and of clocks of its own. All interface text goes through `tr` or `trf`.
- Record keys that exist today stay valid, byte for byte. `best-scores` keeps its type `a{su}`.
- Defaults: no time limit, 1 life. Choices: 5, 10, 20, 30, 60 seconds or custom (1 to 3600); 1 to 99 lives.
- After a mistake with lives left: two seconds, both clocks stand still, clicks do nothing.
- The bar is red for the last quarter. It must not make the map redraw or move.
- `crates/atlas-app/src/updater.rs` has changes by the owner that are not committed. Do not edit, stage or
  revert it. Stage files by name, never with `git add -A`.
- Run commands inside `nix develop`. Every task ends with `cargo test --workspace --all-features`,
  `cargo fmt --check` and `cargo clippy --workspace --all-features --all-targets -- -D warnings` without
  complaints, then a commit in the style of the log ("Let a game ask about natural places") that ends with
  the attribution lines of the session.

## Review Focus

1. The window is hidden past the deadline, so no frame comes: on return the question is lost, but the stopwatch counts only up to the deadline. (Task 1, `a_late_look_does_not_count_past_the_deadline`)
2. The player quits during the two seconds after a mistake and starts another game at once: the old pause changes nothing in the new game. (Task 4, by hand)
3. An older version of the app raised a best score that had a time: the old time is not shown for the new score. (Task 2, `a_time_counts_only_with_its_score`)
4. A mistake on the last question with lives left: the game is over at once, and the result says both. (Tasks 1 and 3)
5. The custom field for seconds is empty: Start is off, and the message is about seconds and not about questions. (Task 3)

## Files

| File | Change |
|---|---|
| `crates/atlas-core/src/timing.rs` | New: `Clock`, `Score` |
| `crates/atlas-core/src/{lib,setup,game}.rs` | Module; new choices and keys; lives |
| `crates/atlas-app/src/settings.rs`, `data/*.gschema.xml` | Saved choices, best times |
| `crates/atlas-app/src/game_menu.rs` | Two rows, custom seconds, best time |
| `crates/atlas-app/src/game_ui.rs`, `style.css` | Time bar, hearts, stopwatch, result lines |
| `crates/atlas-app/src/window.rs`, `window/game.rs`, `map/camera.rs` | Ticking, pause, narrow layout |
| `README.md`, `po/ecumene.pot` | Mention, texts |

---

### Task 1: Rules for lives and time

**Files:** Create `crates/atlas-core/src/timing.rs`; modify `lib.rs`, `setup.rs`, `game.rs` in the same folder. Every `Setup { .. }` literal in the workspace gets the new fields (`seconds: None, lives: 1`), also in `atlas-app`, and `window/game.rs` is adapted just enough to compile and play as before.

**Interfaces — produces:**

```rust
// setup.rs, in Setup
/// How long each question may take, or nothing for any time. Never 0.
pub seconds: Option<u32>,
/// How many mistakes end the game. Never 0.
pub lives: u32,

// timing.rs. Every `now` is a time since any fixed moment.
pub struct Clock { /* private */ }
impl Clock {
    /// Starts with the first question.
    pub fn new(limit: Option<Duration>, now: Duration) -> Self;
    /// The next question comes. Ends a pause.
    pub fn ask(&mut self, now: Duration);
    /// Stands still until the next question.
    pub fn pause(&mut self, now: Duration);
    /// Since the first question, without pauses and never past the end of the current question.
    pub fn elapsed(&self, now: Duration) -> Duration;
    /// Which part of the question's time is left, from 1 to 0. Nothing without a limit.
    pub fn left(&self, now: Duration) -> Option<f64>;
    /// Whether the time is up. Never during a pause.
    pub fn is_up(&self, now: Duration) -> bool;
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Score { pub points: u32, pub millis: Option<u32> }
impl Score { pub fn beats(self, other: Self) -> bool; }

// game.rs
pub enum Verdict {
    Ignored,
    Found(Thing),
    /// The last question was answered rightly.
    Won,
    /// A mistake with lives and questions left. `go_on` asks the next one. Nothing was clicked if time ran out.
    Missed { clicked: Option<Thing>, answer: Thing },
    /// A mistake that ended the game.
    Lost { clicked: Option<Thing>, answer: Thing },
}
impl Game {
    pub fn run_out(&mut self) -> Verdict;   // time is up; Ignored while paused or over
    pub fn go_on(&mut self);                // does nothing unless a mistake is being shown
    pub fn is_paused(&self) -> bool;
    pub fn lives(&self) -> u32;             // left
    pub fn reached_end(&self) -> bool;      // every question was asked and the game is over
}
```

- [ ] **Step 1: Write failing tests for `timing.rs`**, with `s = Duration::from_secs`:

```rust
fn time_runs_without_pauses() {
    let mut c = Clock::new(None, s(100));
    assert_eq!((c.elapsed(s(107)), c.left(s(107)), c.is_up(s(9999))), (s(7), None, false));
    c.pause(s(110));
    assert_eq!(c.elapsed(s(112)), s(10));
    c.ask(s(112));
    assert_eq!(c.elapsed(s(115)), s(13));
}
fn each_question_has_the_whole_time() {
    let mut c = Clock::new(Some(s(10)), s(0));
    assert_eq!((c.left(s(0)), c.left(s(5)), c.left(s(10))), (Some(1.0), Some(0.5), Some(0.0)));
    assert!(!c.is_up(s(9)) && c.is_up(s(10)));
    c.ask(s(4));
    assert_eq!((c.left(s(4)), c.is_up(s(13)), c.is_up(s(14))), (Some(1.0), false, true));
    c.pause(s(9));
    assert_eq!((c.left(s(60)), c.is_up(s(60))), (Some(0.5), false));
}
fn a_late_look_does_not_count_past_the_deadline() {
    let mut c = Clock::new(Some(s(10)), s(0));
    assert_eq!(c.elapsed(s(500)), s(10));
    c.pause(s(500));
    c.ask(s(502));
    assert_eq!(c.elapsed(s(503)), s(11));
}
fn a_shorter_time_decides_between_equal_scores() {
    let of = |points, millis| Score { points, millis };
    assert!(of(6, Some(9000)).beats(of(5, Some(1))));
    assert!(of(5, Some(1)).beats(of(5, Some(2))) && of(5, Some(2)).beats(of(5, None)));
    assert!(!of(5, Some(2)).beats(of(5, Some(2))) && !of(5, None).beats(of(5, Some(2))));
    assert!(!of(0, Some(1)).beats(Score::default()), "nothing to remember");
}
```

- [ ] **Step 2: Write failing tests for `game.rs`** (`with(lives)` is a location game of four places):
  - `lives_forgive_mistakes`: with 2 lives, a wrong click gives `Missed { clicked: Some(clicked), answer }`, marks `Wrong` and `Answer`, `lives() == 1`, `is_paused()`; another click is `Ignored`. After `go_on()`: clicked is `Open`, answer is `Found` (gray), another question is asked, `found() == 0`. A second mistake is `Lost`, `lives() == 0`, `question() == None`, `!reached_end()`.
  - `a_missed_place_stays_open_without_graying_out`: with `gray_out: false` the answer is `Open` after `go_on()`.
  - `a_missed_question_is_not_asked_again`: missing one and answering three ends with `Won`, `found() == 3`, `total() == 4`, `reached_end()`.
  - `running_out_of_time_is_a_mistake`: 1 life: `run_out()` is `Lost { clicked: None, answer }`, no mark is `Wrong`. 2 lives: `Missed { clicked: None, .. }`, and `run_out()` again while paused is `Ignored`.
  - `a_mistake_on_the_last_question_ends_the_game`: 3 lives, three right, then a mistake: `Lost`, `lives() == 2`, `reached_end()`, `!is_paused()`, marks `Wrong` and `Answer` stay.
  - `a_missed_topic_leaves_the_others`: Europe with all three country topics and 2 lives, first question run out: France is `Open` after `go_on()`, and `Found` after its other two are answered.
  - Existing tests: `Lost { clicked: Some(clicked), .. }`, otherwise unchanged.

- [ ] **Step 3: Write a failing test for `Catalog::key`** in `setup.rs`, `time_and_lives_have_records_of_their_own`: for the default setup the key is unchanged; `seconds: Some(10)` appends `:time-10`; `lives: 3` appends `:lives-3`; both append `:time-10:lives-3`, after `:no-gray`.

- [ ] **Step 4: Run** `cargo test -p atlas-core --all-features`. Expected: does not compile, as the names are missing.

- [ ] **Step 5: Implement.** `found` was also the number of the current question: split it into `asked` (index) and `found` (score); `question`, `group` and the double-click rule use `asked`. `question()` stays the missed one during a pause. In `window/game.rs`, `Missed` cannot happen yet, as no setup has more than 1 life.

- [ ] **Step 6: Run all checks. Commit** "Let a game have lives and a clock".

### Task 2: Saving choices and best times

**Files:** Modify `crates/atlas-app/src/settings.rs`, `crates/atlas-app/data/io.github.yaroslavpanasiuk.Ecumene.gschema.xml`, and callers in `game_menu.rs`, `game_ui.rs` and `window/game.rs`.

**Interfaces:**
- Consumes: `Score`, `Setup::{seconds, lives}`.
- Produces: `settings::best(&gio::Settings, key: &str) -> Score`, `settings::record(&gio::Settings, key: &str, score: Score)`.

Schema keys: `game-seconds` (`u`, default 0, 0 is no limit), `game-lives` (`u`, default 1), `best-times` (`a{s(uu)}`, default `{}`: the score and its time in milliseconds under each key of best-scores).

- [ ] **Step 1: Write failing tests.** `raise` becomes `raise(scores: &mut BTreeMap<String, u32>, times: &mut BTreeMap<String, (u32, u32)>, key: &str, score: Score) -> bool`, and `known(scores, times, key) -> Score` reads both.
  - `scores_only_ever_rise` keeps its cases, with `millis: None`.
  - `a_shorter_time_is_a_better_record`: 5 points without a time, then 5 in 9000 (true), 5 in 9500 (false), 5 in 8000 (true), 6 in 20000 (true); `known` is then 6 in 20000.
  - `a_time_counts_only_with_its_score`: `scores = 7`, `times = (5, 8000)`: `known` is 7 without a time, and 7 in 60000 beats it.
  - `a_game_survives_saving` also covers `seconds` of `None` and `Some(10)` and `lives: 3`. A saved `lives` of 0 gives 1, and 500 gives 99.
  - `the_first_game_can_start_at_once` also expects `seconds: None, lives: 1` from the schema's defaults.

- [ ] **Step 2: Run** `cargo test -p atlas-app settings`. Expected: FAIL.
- [ ] **Step 3: Implement.** Callers pass `millis: None` and read `.points` for now.
- [ ] **Step 4: Run all checks. Commit** "Remember the best times of games".

### Task 3: Menu and result

**Files:** Modify `crates/atlas-app/src/game_menu.rs`, `crates/atlas-app/src/game_ui.rs`, `crates/atlas-app/src/window/game.rs` (only what `Ending` needs).

**Interfaces:**
- Consumes: Tasks 1 and 2.
- Produces, in `game_ui.rs`:

```rust
/// Such as 3:42, or 1:02:03 from an hour on. Rounded down.
pub fn time_text(time: Duration) -> String;
/// Such as "55 in 4:10", or "55" without a time.
pub fn score_text(score: Score) -> String;
pub struct Ending {
    /// What was clicked, or nothing if time ran out, and what was asked for.
    pub mistake: Option<(Option<String>, String)>,
    pub reached_end: bool,
    pub score: Score,
    pub total: usize,
    pub best_before: Score,
}
```

- [ ] **Step 1: Write failing tests.**
  - `time_text`: 0 s `0:00`, 59.9 s `0:59`, 222 s `3:42`, 3723 s `1:02:03`.
  - `result_lines`, each a full expected list:
    - wrong click: `That was Laos`, `Mongolia is marked on the map`, `Score: 12 of 57 · 1:05`, `Best: 31 in 4:02`
    - out of time: `Time's up`, `Mongolia is marked on the map`, …
    - all right: `You answered everything!`, `Score: 57 of 57 · 3:42`, `New best score!`
    - end with misses: `You reached the end`, `Score: 55 of 57 · 4:10`, …
    - mistake on the last question with lives left: `You reached the end`, `That was Laos`, `Mongolia is marked on the map`, …
    - equal score, shorter time or no time before: `New best time!`; equal score, longer time: `Best: …`; 0 points: no line about the best, and no time after the score.
  - `summary(catalog, setup: Result<&Setup, String>, best: Score)`: `57 questions · Best: 55 in 4:10` in the form of the existing cases; an `Err(text)` is shown as it is, and Start is off.
  - `parse_number(text, max)` replaces `parse_limit`: existing cases with 99 999, and `"9999"` with 3600 gives 3600.
  - `choice_row(&[u32], Option<u32>) -> u32` replaces `limit_row`, for both lists; 15 seconds is the custom row.

- [ ] **Step 2: Run** `cargo test -p atlas-app game_`. Expected: FAIL.
- [ ] **Step 3: Implement.** In "Game", after "Questions" and its custom field: `adw::ComboRow` "Time per Question" with `No Limit`, `5 seconds` … `60 seconds` (`trf("{} seconds", …)`), `Custom`; `adw::EntryRow` "Seconds per Question", 15 at first, shown for Custom; `adw::SpinRow` "Lives", 1 to 99, step 1, subtitle "How many mistakes end the game". Then "Gray Out Guessed Places". `Form::setup` returns `Result<Setup, String>` with `Enter a number of questions` or `Enter a number of seconds`. Choosing Custom focuses its field, as for questions. All three rows report changes, so that the best score follows.
- [ ] **Step 4: Run all checks. Commit** "Offer a time limit and lives in the game menu".

### Task 4: Playing with time and lives

**Files:** Modify `crates/atlas-app/src/game_ui.rs`, `style.css`, `window.rs`, `window/game.rs`, `map/camera.rs`, `README.md`, `po/ecumene.pot`.

**Interfaces:**
- Consumes: everything above.
- Produces:

```rust
// camera.rs
/// Whether the middle of a box is on the screen.
pub fn shows(&self, bbox: [f32; 4], size: (f32, f32)) -> bool;
// map/mod.rs
pub fn is_in_view(&self, bbox: [f32; 4]) -> bool;
// game_ui.rs, Bar
pub time_left: gtk::ProgressBar,  // a second top bar of the window's ToolbarView
pub status: gtk::Box,             // hearts and count, then the stopwatch
pub fn begin(&self, has_flags: bool, has_limit: bool, has_lives: bool);
pub fn tell(&self, text: &str);   // instead of the question, as `over` does
pub fn lives(&self, left: u32);   // "♥ 2", read out as "Lives: 2"
pub fn clock(&self, elapsed: Duration, left: Option<f64>);
```

- [ ] **Step 1: Write a failing test** in `camera.rs`, `a_box_is_in_view_if_its_middle_is`: a camera framed on a box shows it; panned by twice the window's width it does not.
- [ ] **Step 2: Run** `cargo test -p atlas-app camera`. Expected: FAIL. **Implement** `shows` and `is_in_view`; expected: PASS.
- [ ] **Step 3: Implement the bar.** `time_left` is 4 px high without rounded ends or margins, visible only in games with a limit, and stays there (still) in pauses and after the end, so that the map does not move. It has the class `short` while `left <= 0.25`, which colours it with `--error-bg-color`; otherwise it has the accent colour. Its accessible label is "Time left". `clock` sets the stopwatch label only if its text changed. The stopwatch has the class `numeric`. The existing 720sp breakpoint makes `status` vertical.
- [ ] **Step 4: Implement ticking** in `window/game.rs`. `Round` gets `clock: Clock` and `millis: u32`, the time at the last right answer. The time is `glib::monotonic_time()`. `begin_game` adds a tick callback to the window's `game_bar.root`, which:
  - ends once `game_starts` has moved on from this game's number, or the game is over;
  - calls `bar.clock(..)`, and if `clock.is_up(now)`, handles `game.run_out()` through the same function as the verdict of a click.
- [ ] **Step 5: Implement verdicts** in one function, `follow(verdict)`, used by clicks and by the tick:
  - `Found`, `Won`: `millis = elapsed(now)`; `clock.ask(now)` for `Found`; `settings::record`.
  - `Missed`: `clock.pause(now)`; `bar.tell("That was …" or "Time's up")`; fly with `with_surroundings` only if the answer is not in view; after `const LESSON: Duration = Duration::from_secs(2)`, and only if `game_starts` still wants this game's number: `game.go_on()`, `clock.ask(now)`, `refresh_game(None)`.
  - `Lost`, `Won`: the result, with the map flying to the answer as before; the stopwatch then shows `millis`.
  - `Look::playing` is `game.question().is_some() && !game.is_paused()`.
- [ ] **Step 6: Run all checks**, then `po/update.sh`. README: the line about games mentions the time limit, lives and best times.
- [ ] **Step 7: Try it** with `cargo run --release -p atlas-app`, and note what was seen:
  - 5 seconds, 3 lives: the bar shrinks smoothly, turns red, and "Time's up" costs a heart; wrong click; third mistake ends the game.
  - Quit during the two seconds and start another game at once: its first question stays, its clock starts at 0:00.
  - No limit, 1 life: as before, plus the stopwatch. No bar, no hearts.
  - Hide the window past a deadline and return.
  - Flags at 360 px width, light and dark: nothing is cut off.
  - Play the same small game twice with a full score: "New best time!" only if faster; the menu shows it.
- [ ] **Step 8: Commit** "Play against the clock and with several lives".
