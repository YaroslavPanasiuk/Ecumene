# Known Means Ten Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax.

**Goal:** A country is Known only at a score of 10, and the map in Learn shows every score in a shade of its own.

**Architecture:** `atlas-core` replaces the confidence of a question with a score, and hands out a `Level` (not asked,
or a score) for each place. `Step` stays as the name of a range of levels. The theme colours levels; the legend draws
all levels of a step.

**Tech Stack:** Rust, GTK 4.14, libadwaita 1.7, serde, gettext.

**Spec:** `docs/superpowers/specs/2026-12-28-known-means-ten-design.md`

## Global Constraints

- `practice.json` keeps its name and fields, except that `score` replaces `confidence`. Old files must load.
- Right: +1, at most 10. Mistake: a third, rounded down. Practise 0–3, Learning 4–9, Known 10.
- Mistakes are still learnt after three right answers in a row.
- No orange or red. "Not asked" keeps `empty_land()`.
- `atlas-core` stays free of GTK. All interface text goes through `tr` or `trf`.
- Run everything in `nix develop -c …`; tests with a display with `GSETTINGS_BACKEND=memory`, in a headless session.
- Work on the branch `known-means-ten`. Commit messages are one plain sentence.

## Review Focus

1. A file from before, with `confidence` and no `score`: a run of 7 is 7 of 10, and a mistake right after makes it 2.
   (Task 1)
2. A file changed by hand, with a score of 99: it counts as 10, and a mistake makes it 3. (Task 1)
3. A question that was only missed is Practise at 0, not "Not asked". (Task 1)
4. The score rises within a level: the map must repaint although the step is the same. (Task 2)
5. Names stay readable on every shade in every theme, and the legend fits a 360 × 300 window. (Task 2)

---

### Task 1: The score

**Files:** `crates/atlas-core/src/progress.rs`, `crates/atlas-core/src/game.rs`, both with their tests.

**Interfaces, produced**, in `atlas_core::progress`:

- `pub const FULL: u8 = 10`
- `enum Level { NotAsked, Asked(u8) }` with `Clone, Copy, Debug, PartialEq, Eq` and `fn step(self) -> Step`
- `Step::levels(self) -> Vec<Level>`: all levels of the step, from low to high
- `Progress::level(&self, id: &str) -> Level`, `Progress::score(&self, id: &str) -> u8` (0 if never asked)
- `levels(world: &World, topic: Topic, progress: &Progress) -> Vec<Option<Level>>`

`Progress::confidence` goes away. `Progress::step` and `steps` stay until Task 2, on top of `level`, so that the app
compiles.

- [ ] **Step 1: Write the failing tests** in `progress.rs`, in place of those about confidence and its limits:

```rust
#[test]
fn a_mistake_leaves_a_third_of_the_score() {
    let of = |right: usize, then: &[bool]| after(&[&vec![true; right], then].concat()).score("flag:FRA");
    assert_eq!([of(0, &[]), of(1, &[]), of(9, &[]), of(10, &[]), of(30, &[])], [0, 1, 9, 10, 10]);
    assert_eq!([of(0, &[false]), of(2, &[false]), of(9, &[false]), of(30, &[false])], [0, 0, 3, 3]);
    assert_eq!(of(9, &[false, true]), 4);
}

#[test]
fn known_takes_ten() {
    let step = |right| after(&vec![true; right]).level("flag:FRA").step();
    assert_eq!([step(1), step(3), step(4), step(9), step(10)],
        [Step::Practise, Step::Practise, Step::Learning, Step::Learning, Step::Known]);
    assert_eq!(after(&[]).level("flag:FRA"), Level::NotAsked);
    assert_eq!(after(&[false]).level("flag:FRA"), Level::Asked(0));
}

#[test]
fn every_level_belongs_to_its_step() {
    let all: Vec<Level> = Step::ALL.into_iter().flat_map(Step::levels).collect();
    let expected = [Level::NotAsked].into_iter().chain((0..=FULL).map(Level::Asked));
    assert_eq!(all, expected.collect::<Vec<_>>());
    assert!(Step::ALL.into_iter().all(|step| step.levels().iter().all(|l| l.step() == step)));
}

#[test]
fn earlier_files_start_from_the_run_of_right_answers() {
    let read = |record: &str| -> Progress {
        serde_json::from_str(&format!(r#"{{"questions":{{"flag:FRA":{record}}}}}"#)).unwrap()
    };
    let mut old = read(r#"{"right":8,"wrong":1,"in_a_row":7,"confidence":0.97,"last":5}"#);
    assert_eq!(old.level("flag:FRA"), Level::Asked(7));
    old.note("flag:FRA", false, 9);
    assert_eq!(old.score("flag:FRA"), 2);
    assert_eq!(read(r#"{"right":40,"in_a_row":40}"#).score("flag:FRA"), 10);
    let mut edited = read(r#"{"right":1,"score":99}"#);
    assert_eq!(edited.score("flag:FRA"), 10);
    edited.note("flag:FRA", false, 9);
    assert_eq!(edited.score("flag:FRA"), 3);
}
```

  Change `each_place_has_the_step_of_its_question` to `levels`, expecting
  `[Some(Level::NotAsked), None, Some(Level::Asked(1)), None]`. `a_mistake_is_learnt_after_three_right_answers_in_a_row`
  stays as it is. In `game.rs`, `weak_spots_tend_to_come_first` notes 10 right answers instead of 20, same limits.
- [ ] **Step 2: Run** `nix develop -c cargo test -p atlas-core`. Expected: it does not compile, there is no `score`.
- [ ] **Step 3: Implement.** `Record.confidence: f64` becomes `score: Option<u8>`; nothing means a file from before,
  read as `in_a_row`, at most `FULL`. `note` takes the score before it changes `in_a_row`. In `game.rs`, `weight(score: u8)`
  is `1.0 - 0.9 * score / FULL`.
- [ ] **Step 4: Run** it again, with `--all-features`. Expected: all pass.
- [ ] **Step 5: Commit** "Ask for ten right answers before something is known".

### Task 2: The shades

**Files:** `crates/atlas-app/src/map/colors.rs`, `map/mod.rs`, `map/render.rs`, `progress_ui.rs`, `hover_card.rs`,
`window.rs`, `window/game.rs` (tests); `README.md`, the metainfo, `po/ecumene.pot`.

**Interfaces.** Consumed: Task 1. Produced:

- `Theme::level(&self, level: Level) -> Rgb` instead of `Theme::step`; `Theme::progress(&self, Option<Level>) -> Rgb`
- `MapView::set_progress` and `progress` hold `Option<Vec<Option<Level>>>`; `Panel::show` takes `Option<&[Option<Level>]>`
- `progress_ui::level_text(level: Option<Level>) -> String`; `Popover::present` takes `Option<Level>`

Colours as lightness, chroma, hue for `oklch`, mixed evenly from the first to the last score of a level:

| Scores | Light | Dark |
|---|---|---|
| 0 → 3 | 0.90, 0.11, 100 → 0.85, 0.14, 115 | 0.38, 0.075, 98 → 0.405, 0.08, 113 |
| 4 → 9 | 0.79, 0.12, 135 → 0.69, 0.14, 147 | 0.45, 0.09, 137 → 0.505, 0.105, 147 |
| 10 | 0.59, 0.15, 150 | 0.575, 0.16, 150 |

They were tried against the limits below for the default text and conflict colours, not yet for every theme. If a test
fails, move the colours, not the limits.

- [ ] **Step 1: Write the failing tests.** `steps_can_be_told_apart` becomes `levels_can_be_told_apart`, for all levels in
  all `themes()`: each is at least 0.06 from the sea and from "Not asked", and 0.1 from every conflict colour; text has a
  contrast of 3.0; neighbours within a step differ by at least 0.01, the last of a step and the first of the next by 0.045,
  scores 9 and 10 by 0.08; from score 0 on, lightness falls in light themes and rises in dark ones; hues lie in 90..170.
  In `progress_ui.rs`:

```rust
#[test]
fn the_score_is_told() {
    assert_eq!(level_text(Some(Level::Asked(6))), "Learning, 6 of 10");
    assert_eq!(level_text(Some(Level::Asked(0))), "Practise, 0 of 10");
    assert_eq!(level_text(Some(Level::Asked(10))), "Known, 10 of 10");
    assert_eq!([level_text(Some(Level::NotAsked)), level_text(None)], ["Not asked", "No question"]);
}
```

  In `window/game.rs`, `know_france` notes 10 right answers; `step_of` becomes `level_of`; one right answer in a game gives
  `Asked(1)`; the card says "Known, 10 of 10". New, `each_right_answer_changes_the_map`: after 4 and then 5 right answers
  about France, each followed by `show_layers`, `level_of` is `Asked(4)`, then `Asked(5)`, and the count of Learning stays 1.
- [ ] **Step 2: Run** `nix develop -c cargo test -p atlas-app`. Expected: it does not compile, there is no `level_text`.
- [ ] **Step 3: Implement.** `swatch(step)` paints one vertical stripe of equal width for each of `step.levels()`; the
  swatches of all steps are 36 wide instead of 18 so that they line up. The text is `trf("{}, {} of {}", …)` with a comment
  for translators. Remove `Progress::step` and `steps`.
- [ ] **Step 4: Texts.** README, "See what you know": the map shows from yellow to green how well you know each country; it is
  known after ten right answers, and a mistake takes away two thirds. Metainfo to match if it names the colour. Run
  `nix develop -c po/update.sh`.
- [ ] **Step 5: Run** `cargo fmt --check`, `cargo clippy --workspace --all-features --all-targets -- -D warnings` and
  `cargo test --workspace --all-features`, then `cargo test -p atlas-app -- --ignored` with a display,
  `the_panel_fits_a_narrow_window` also with `SIZE=360x300`. Expected: all pass.
- [ ] **Step 6: Look at it** in light and dark, with a practice file in a data folder of its own that has every score.
  Never use the player's own file.
- [ ] **Step 7: Commit** "Show every score in a shade of its own".
