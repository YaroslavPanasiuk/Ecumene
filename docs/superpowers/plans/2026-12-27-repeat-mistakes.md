# Unlimited Lives, Repeated Mistakes and Both Flags Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Games can go on without a last life, repeat mistakes until all is right, and show the flag of a place
that was clicked by mistake.

**Architecture:** `Setup` in `atlas-core` gets optional lives and a `repeat` flag; `Game` already repeats
questions for My Mistakes and does so for both now. The app saves the choices, offers them in the menu, and
shows them in the top bar and the result.

**Tech Stack:** Rust, GTK 4, libadwaita, GSettings, gettext.

**Spec:** `docs/superpowers/specs/2026-12-27-repeat-mistakes-design.md`

## Global Constraints

- `atlas-core` stays free of GTK, files and clocks. All interface text goes through `tr` or `trf`, as whole
  sentences, with a `Translators:` comment where the meaning is not plain.
- Existing best-score keys and the order that a seed gives stay as they are.
- Run commands in `nix develop -c …`. Tests that need a display run with `GSETTINGS_BACKEND=memory`.
- Commit messages end with `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. Custom lives left empty, then Repeat Mistakes turned on: the hidden field does not block Play. (Task 2)
2. Unlimited lives and a mistake on the last question: the game ends as "You reached the end". (Task 1)
3. Only one question left, missed again and again: it is asked again each time, and counts once as missed. (Task 1)
4. The clicked place has no flag: the explanation is the one from before, with one flag. (Task 3)
5. Two flags and long names in a narrow window: nothing is cut off. (Task 3, by eye)

## Tasks

### Task 1: Rules

**Files:** Modify and test `crates/atlas-core/src/setup.rs`, `crates/atlas-core/src/game.rs`. Adapt every
`Setup { … }` literal: `ready.rs`, `tests/setup.rs`, `tests/history_data.rs`, and in the app `store.rs`,
`settings.rs`, `game_menu.rs`, `window/game.rs` (`lives: Some(1)`, `repeat: false`).

**Produces:**
- `Setup.lives: Option<u32>` (nothing for unlimited, never `Some(0)`), `Setup.repeat: bool`
- `Setup::repeats(&self) -> bool`: `repeat`, or `pick` is `Mistakes`
- `Setup::has_lives(&self) -> bool`: whether lives are worth telling: not `Some(1)`, and not `repeats()`
- `Setup::has_score(&self) -> bool`: `!repeats()`
- `Game::lives(&self) -> Option<u32>`
- `Game::right_first_time(&self) -> usize`: questions answered rightly that were never missed in this game

- [ ] **Step 1: Write the failing tests.** In `setup.rs`, with `key` for `Catalog::new(&world()).key(…)`:

```rust
#[test]
fn unlimited_lives_have_scores_of_their_own() {
    let of = |lives| key(&Setup { lives, ..setup(&[Location], &Continent::ALL) });
    assert!(!of(Some(1)).contains("lives"), "as before");
    assert!(of(Some(99)).ends_with(":lives-99"));
    assert!(of(None).ends_with(":lives-unlimited"));
}

#[test]
fn games_that_repeat_have_no_score_and_no_lives() {
    let usual = setup(&[Location], &[Africa]);
    let repeat = Setup { repeat: true, lives: Some(3), ..usual.clone() };
    let mistakes = Setup { pick: Pick::Mistakes, ..usual.clone() };
    for s in [&repeat, &mistakes] {
        assert!(s.repeats() && !s.has_score() && !s.has_lives());
    }
    assert!(usual.has_score() && !usual.has_lives());
    assert!(Setup { lives: None, ..usual }.has_lives());
    assert!(key(&repeat).ends_with(":repeat"));
}
```

  In `game.rs`, using its helpers `world`, `setup`, `on`, `answer`:

```rust
#[test]
fn unlimited_lives_last_until_every_question_was_asked() {
    let setup = Setup { lives: None, ..setup(&[Topic::Location]) };
    let mut g = Game::new(&world(), &setup, &Progress::default(), 1).unwrap();
    for _ in 1..g.total() {
        assert!(matches!(g.run_out(), Verdict::Missed { .. }));
        g.go_on();
    }
    assert!(matches!(g.run_out(), Verdict::Lost { .. }));
    assert!(g.reached_end() && g.found() == 0 && g.lives().is_none());
}

#[test]
fn any_game_can_repeat_mistakes_until_all_is_right() {
    for pick in [Pick::Random, Pick::WeakFirst] {
        let setup = Setup { repeat: true, pick, ..setup(&[Topic::Location]) };
        let mut g = Game::new(&world(), &setup, &Progress::default(), 1).unwrap();
        let missed = answer(&g);
        g.run_out();
        g.go_on();
        assert_ne!(answer(&g), missed, "others come first");
        while g.found() + 1 < g.total() {
            assert!(matches!(g.judge(&on(answer(&g))), Verdict::Found(_)));
        }
        assert_eq!(answer(&g), missed);
        for _ in 0..3 {
            assert!(matches!(g.run_out(), Verdict::Missed { .. }));
            g.go_on();
        }
        assert_eq!(g.judge(&on(missed)), Verdict::Won);
        assert_eq!((g.found(), g.total(), g.right_first_time()), (4, 4, 3));
    }
}
```

- [ ] **Step 2: Run** `cargo test -p atlas-core`. Expected: it does not compile, as the fields are missing.
- [ ] **Step 3: Implement.** Keys add `:lives-unlimited` for no limit and `:repeat` at the end if `repeat` is
  set. `Game.practice` becomes `repeats`, set from `Setup::repeats()`. `reached_end` holds without a question
  and with `lives != Some(0)`. `Game` keeps the ids of missed questions in a `HashSet<String>`. Update the
  comments that say only My Mistakes repeats. In the app, change only what it takes to compile; until Task 2
  the saved number maps to `Some`, and until Task 3 the bar gets `unwrap_or(1)`.
- [ ] **Step 4: Run** `cargo test --workspace --all-features`. Expected: all pass, with old key tests unchanged.
- [ ] **Step 5: Commit** "Let any game repeat mistakes or go on without a last life".

### Task 2: Settings and menu

**Files:** Modify and test `crates/atlas-app/src/settings.rs`, `game_menu.rs`, and the test `the_rules_are_folded`
in `window/game.rs`; modify `data/io.github.yaroslavpanasiuk.Ecumene.gschema.xml`.

**Consumes:** `Setup.{lives, repeat}`, `Setup::{repeats, has_lives}`.
**Produces:** the choices reach `Window::start_game` in a `Setup`; `rules(&Setup)` tells them, also in Learn.

- [ ] **Step 1: Write the failing tests.**
  - `settings.rs`: `a_game_survives_saving` also covers `lives: None` and `repeat: true`; a saved number of
    lives means `[(0, None), (1, Some(1)), (99, Some(99)), (500, Some(99))]`; the first game has `Some(1)` and
    `repeat: false`.
  - `game_menu.rs`, `rules_say_what_is_unusual`: `lives: None` gives "Unlimited lives"; `repeat: true` with
    `lives: Some(3)` gives "Mistakes are repeated"; `Pick::Mistakes` with `repeat: true` still gives nothing.
  - `game_menu.rs`:

```rust
#[test]
fn lives_are_a_choice_or_a_number() {
    let saved = [Some(1), Some(3), Some(5), Some(10), None, Some(99)];
    assert_eq!(saved.map(lives_row), [0, 1, 2, 3, 4, 5]);
    for (row, lives) in (0..).zip(saved) {
        assert_eq!(chosen_lives(row, "99"), Some(lives));
    }
    assert_eq!(chosen_lives(5, "500"), Some(Some(99)));
    assert_eq!(["", "0"].map(|typed| chosen_lives(5, typed)), [None, None]);
}
```

  - `the_rules_are_folded`: "Lives" is an `adw::ComboRow`; row 1 gives "3 lives". Then: row 5 with an empty
    "Number of Lives" unfolds the rules, which say "Enter a number of lives"; turning on "Repeat Mistakes" hides
    both rows and the subtitle ends in "Mistakes are repeated"; turning it off shows row 5 again; choosing My
    Mistakes hides the switch.
- [ ] **Step 2: Run** `cargo test -p atlas-app`. Expected: it does not compile, as `lives_row` is missing.
- [ ] **Step 3: Implement.**
  - Schema: `game-lives` 0 means unlimited, said in its summary; new key `game-repeat`, `b`, default `false`.
  - `fn lives_row(lives: Option<u32>) -> u32` and `fn chosen_lives(row: u32, typed: &str) -> Option<Option<u32>>`
    over `const LIVES: [u32; 4] = [1, 3, 5, 10]`, then "Unlimited", then "Custom".
  - `Form.lives` becomes a combo row with its subtitle from before; `Form.life_count`, an entry "Number of
    Lives", is visible for Custom only and starts with the saved custom number, otherwise 2.
  - `Form.repeat`, a switch after the lives: "Repeat Mistakes", "Missed questions come back until each is
    right". Hidden for My Mistakes. Both lives rows are hidden while the game repeats.
  - `Form::setup` takes `Some(1)` for a hidden number of lives that makes no sense.
  - `rules` lists questions, lives, seconds, "Mistakes are repeated", "Places stay coloured".
- [ ] **Step 4: Run** `cargo test -p atlas-app`, then
  `GSETTINGS_BACKEND=memory cargo test -p atlas-app -- --ignored the_rules_are_folded`. Expected: all pass.
- [ ] **Step 5: Commit** "Offer unlimited lives and repeating mistakes".

### Task 3: Top bar and result

**Files:** Modify and test `crates/atlas-app/src/game_ui.rs`, `crates/atlas-app/src/window/game.rs`; modify
`crates/atlas-app/src/window.rs` (the setters for narrow windows).

**Consumes:** `Game::{lives, right_first_time}`, `Setup::{repeats, has_lives}`, `Place::flag()`.
**Produces:**
- `Bar::lives(&self, left: Option<u32>)`: "♥ ∞", spoken "Unlimited lives", without a number
- `Mistake.clicked_flag: Option<gdk::Paintable>`, only set together with `flag`
- `Mistake::new(clicked: Option<(String, Option<&[u8]>)>, answer: String, prompt: &Prompt) -> Self`
- `Ending.first_time: Option<usize>`, only for games that repeat

- [ ] **Step 1: Write the failing tests** in `game_ui.rs`:

```rust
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
```

  It replaces `practice_has_no_best_score`. Also `a_lesson_can_show_both_flags`, for a function
  `lesson_parts(&Mistake) -> Option<(String, String)>`: with both flags it gives "That was Laos" and "Mongolia
  has this flag"; with only the right flag, or without a click, nothing. In `window/game.rs`, a display test
  `a_wrong_flag_is_shown`: in a flag game with `lives: None`, judge a click on another open place with a flag;
  both pictures of the bar are visible, and after `go_on` only the question's is. Repeat it with the clicked
  place's flag removed from the world, or with a place that has none: one picture is visible.
- [ ] **Step 2: Run** `cargo test -p atlas-app`. Expected: it does not compile, as the fields are missing.
- [ ] **Step 3: Implement.**
  - The top bar shows two pairs of a flag and its sentence: the clicked one first, then the right one. They are
    beside each other, and below each other in narrow windows, set by the breakpoint that stacks `status`.
    Flags keep the size `LESSON_FLAG`. Without both flags the bar works as before.
  - The result shows each flag below the line that speaks of it. `Panel` gets a second picture like the first.
  - The new line replaces "Score: …"; the time stays.
  - `window/game.rs` passes `Setup::has_lives()` to `Bar::begin`, and in `mistake` the clicked place's flag.
- [ ] **Step 4: Run** `cargo test -p atlas-app`, then all display tests with
  `GSETTINGS_BACKEND=memory cargo test -p atlas-app -- --ignored`. Expected: all pass.
- [ ] **Step 5: Look at it** in the running app, wide and at the smallest width: a wrong flag in the bar and in
  the result, with long names; `♥ ∞`; the result of a game that repeats. Nothing is cut off.
- [ ] **Step 6: Commit** "Show the flag of the place that was clicked".

### Task 4: Texts and checks

**Files:** Modify `README.md`, `crates/atlas-app/data/io.github.yaroslavpanasiuk.Ecumene.metainfo.xml`,
`po/ecumene.pot`.

- [ ] **Step 1:** Describe the three changes in the README's paragraphs on playing and practising, and in the
  metainfo where it describes games.
- [ ] **Step 2:** Run `po/update.sh`. Expected: `ecumene.pot` has "Repeat Mistakes" and "Unlimited lives".
- [ ] **Step 3:** Run what CI runs: `cargo fmt --check`, `cargo clippy --workspace --all-features --all-targets
  -- -D warnings`, `cargo test --workspace --all-features`. Expected: no complaints.
- [ ] **Step 4: Commit** "Describe unlimited lives and repeated mistakes".
