# Reminders of Country, Capital and Flag Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every guess about a country, right or wrong, reminds the player of its place, capital and flag.

**Architecture:** A new `reminder.rs` holds `Profile` (name, capital, flag of one country) and `Card`, the small
widget after a right guess. `Mistake` in `game_ui.rs` is rebuilt from two profiles, for the top bar and the
result. `window/game.rs` decides when the card is shown and which country shines. `atlas-core` does not change.

**Tech Stack:** Rust, GTK 4, libadwaita, gettext.

**Spec:** `docs/superpowers/specs/2027-01-01-country-reminders-design.md`

## Global Constraints

- All interface text goes through `tr` or `trf`, with a `Translators:` comment where the meaning is not plain.
- Everything over the map has the class `over-map`, and takes its room from margins, not padding.
- The card stays 4 seconds. The 5 seconds of a mistake (`LESSON`) and `LESSON_MIN` stay.
- Scores, clocks and the order of questions do not change. No new setting, no new data.
- Run commands in `nix develop -c …`. Tests that need a display run with `GSETTINGS_BACKEND=memory`.
- Before Task 1, the changes that were already in the working tree (the `over-map` styling) must be committed
  by the owner or with their consent. They touch the same files and must not end up in these commits.
- Commit by path. Messages end with `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. The next question of a mixed game is about the country just found: no card, and it does not shine. (Task 2)
2. Two right guesses within four seconds: the first timer leaves the second card alone. (Task 2)
3. The window is resized while the card is there: card and shine stay together. (Task 2)
4. Two countries with long names, flags and capitals at 360 × 300: nothing is cut off, and the buttons of the
   result can be reached. (Task 1)
5. A state without a known capital or flag: no empty line, no empty frame. (Task 1)

## Tasks

### Task 1: Explain mistakes with both countries' facts

**Files:**
- Create: `crates/atlas-app/src/reminder.rs`; add `mod reminder;` to `main.rs`
- Modify and test: `crates/atlas-app/src/game_ui.rs`, `crates/atlas-app/src/window/game.rs`

**Produces:**
- `reminder::Profile { pub name: String, pub capital: Option<String>, pub flag: Option<gdk::Paintable> }`
- `Profile::named(name: &str) -> Self`: a name only
- `Profile::of(place: &Place, size: (f32, f32)) -> Self`: from `name`, `facts.capital` and `Place::flag()`;
  `size` is height and greatest width
- `Profile::has_facts(&self) -> bool`: whether there is a capital or a flag
- `reminder::capital_text(capital: &str) -> String`: `trf("Capital: {}", …)`
- `Mistake { clicked: Option<Profile>, answer: Profile, asks_flag: bool }` and
  `Mistake::new(clicked: Option<Profile>, answer: Profile, topic: Topic) -> Self`. `asks_flag` is true if the
  topic is `Flag` and the answer's flag can be shown.
- `game_ui::lesson_flag_size(is_large: bool) -> (f32, f32)`: `LESSON_FLAG` or `SMALL_LESSON_FLAG`

**Decisions:**
- `mistake(world, missed, clicked, is_large)` in `window/game.rs` builds profiles with `Profile::of` for places
  if `missed.topic.group()` is nothing, and with `Profile::named` for everything else.
- `lesson_name` goes, as the capital now has a line of its own.
- Sentences stay: "That was {}", "Time's up", then "{} has this flag" if `asks_flag`, else "{} is marked on the
  map".
- Top bar: two columns (rows in narrow windows) if something was clicked and either profile has facts. Otherwise
  one column with the joined sentence of `lesson_text`, and the answer's facts if it has any.
- The capital is a label of class `caption` directly below its sentence and above the flag, so that it stays
  beside the flag in narrow windows. It is hidden without a capital, and while a question is asked.
- Result: each sentence is followed by its flag, then by its capital line.
- The texts and flags of the result, not its buttons, go into a `gtk::ScrolledWindow` with
  `hscrollbar_policy` `Never`, `propagate_natural_height` and `propagate_natural_width`, so that low windows
  keep the buttons.

- [ ] **Step 1: Write the failing tests.** In `reminder.rs`:

```rust
#[test]
fn a_profile_leaves_out_what_is_not_known() {
    assert!(!Profile::named("Laos").has_facts());
    let capital = Some("Vientiane".to_string());
    assert!(Profile { capital, ..Profile::named("Laos") }.has_facts());
    let flag = Some(gdk::Paintable::new_empty(3, 2));
    assert!(Profile { flag, ..Profile::named("Laos") }.has_facts());
}
```

In the tests of `game_ui.rs`, build `mistake(clicked, answer)` from `Profile::named`. `with_flag` gives the answer
a flag and sets `asks_flag`. Remove `a_lesson_about_a_capital_names_it`, adapt `a_lesson_can_show_both_flags` to
the rule for two columns, and add:

```rust
#[test]
fn the_result_tells_both_capitals() {
    let of = |name, capital: &str| Profile { capital: Some(capital.into()), ..Profile::named(name) };
    let clicked = Some(of("Laos", "Vientiane"));
    let shown = Mistake::new(clicked, of("Mongolia", "Ulaanbaatar"), Topic::Location);
    let lines = result_lines(&Ending { mistake: Some(shown), ..ending(of_score(0, 0)) });
    let expected = [
        "That was Laos",
        "Capital: Vientiane",
        "Mongolia is marked on the map",
        "Capital: Ulaanbaatar",
        "Score: 0 of 57",
    ];
    assert_eq!(lines, expected);
}
```

(`of_score` stands for the `of(points, millis)` that the tests already have.)

- [ ] **Step 2: See them fail.** `nix develop -c cargo test -p atlas-app` does not compile: no `Profile`.
- [ ] **Step 3: Implement** the interfaces and decisions above, and run the same command until it passes.
- [ ] **Step 4: Write the tests with a display** in `window/game.rs`:
  - `a_wrong_flag_is_shown`: repeat its first game for `Topic::Location`, `Topic::Flag` and `Topic::Capital`.
    After the miss, the bar has 2 pictures, both sentences, and the "Capital: …" of each place that has one.
    The sentence about the answer is "has this flag" only for `Topic::Flag`. Without the clicked place's flag
    there is 1 picture, and still two columns.
  - `a_mistake_about_nature_only_names`: a `Topic::Nature(Group::Seas)` game with `lives: None`; after
    `run_out` the bar has 0 pictures and no text that starts with "Capital:".
  - `the_question_fits`: both profiles have the long name, a flag, and the capital "Edinburgh of the Seven Seas".
  - `nothing_covers_the_result`: also miss by a click on a country with a flag and a capital. At both sizes
    the result and its three buttons lie within the window.
- [ ] **Step 5: Run them.**
  `GSETTINGS_BACKEND=memory nix develop -c cargo test -p atlas-app -- --ignored window::game` passes, including
  `both_flags_fit_a_narrow_window` and `the_map_does_not_move_when_a_mistake_is_explained`.
- [ ] **Step 6: Commit** the four files: "Tell capital and flag after every mistake".

### Task 2: Remind after a right guess

**Files:**
- Modify and test: `crates/atlas-app/src/reminder.rs`, `crates/atlas-app/src/window.rs`,
  `crates/atlas-app/src/window/game.rs`

**Consumes:** `Profile`, `Profile::of`, `capital_text`.

**Produces:**
- `reminder::Card { pub root: gtk::Box, … }` with `new()`, `show(&self, profile: &Profile)` and `hide(&self)`
- `gives_away(next: &Question, shown: Thing) -> bool` in `window/game.rs`: `next.thing` is `shown`, or
  `next.answers` contains it
- On `Window`: `reminder: reminder::Card`, `shining: Cell<Option<Thing>>`, `shines: Cell<u32>`

**Decisions:**
- Card: `halign` Start, `valign` End, margins of `side::MARGIN`, `can_target(false)`, class `over-map`, hidden at
  first. Inside: the icon `object-select-symbolic`, the flag at most 32 × 48, then the name (`heading`) above the
  capital (`caption`). Name and capital wrap. What is not known is hidden. Add it as an overlay before
  `result.root`.
- `refresh_game` loses its argument and reads `shining`. A place that shines is `Mark::Right` even if it has
  turned gray. Features keep today's rule, only while `Mark::Open`.
- `const REMINDER: Duration = Duration::from_secs(4);` for places. Features keep `FLASH`.
- `fn remind(self: &Rc<Self>, right: Thing)`, on `Verdict::Found`: calls `stop_reminding`. If the next question
  `gives_away` the thing, that is all. Otherwise it sets `shining`, shows the card for a place, and starts a
  timer that only acts if `shines` still has the number from its start.
- `fn stop_reminding(&self)`: adds one to `shines`, empties `shining`, hides the card. Called on `Found` (through
  `remind`), `Won`, `Missed`, `Lost`, in `begin_game` and in `leave_game`; not on `Ignored`. The timer calls it
  too, then `refresh_game`.
- In `follow`, this happens before `refresh_game`. The old timer inside `refresh_game` goes.
- The marks that `judge` uses do not change, so a click on a shining country means what it meant before.

- [ ] **Step 1: Write the failing tests** in `window/game.rs`. Without a display:

```rust
#[test]
fn a_reminder_never_answers_the_next_question() {
    let place = |id| Thing::Place(atlas_core::model::PlaceId(id));
    let next = Question {
        id: "x".into(),
        prompt: atlas_core::game::Prompt::Name("x".into()),
        thing: place(1),
        answers: vec![place(1), place(2)],
        topic: Topic::Flag,
    };
    assert!(gives_away(&next, place(1)) && gives_away(&next, place(2)));
    assert!(!gives_away(&next, place(3)));
}
```

  With a display (`#[gtk::test]`, `#[ignore = "needs a display"]`), answering by a `Click` on `question().thing`:
  - `a_right_guess_is_followed_by_a_reminder`: for each of the three topics, with `gray_out` on and off, the
    card is mapped, has the country's name and capital, and the look marks the place `Right`. The next question
    is asked at once. After `resize` both are still so. After 4.5 seconds the card is hidden and the place is
    not `Right`.
  - `a_reminder_ends_with_the_next_guess`: a second right guess after 2 seconds shows the second country, which
    is still there 2.5 seconds later. A `run_out` then hides the card at once, as does `leave_game`.
  - `a_reminder_does_not_outlast_the_game`: with `limit: Some(1)`, a right answer shows the result and no card.
  - `a_reminder_is_out_of_the_way`: at 1280 × 720 and 360 × 300 the card lies within the window, meets neither
    question, status nor Quit, and `root.can_target()` is false.
- [ ] **Step 2: See them fail.** `nix develop -c cargo test -p atlas-app` does not compile: no `gives_away`.
- [ ] **Step 3: Implement** the interfaces and decisions above.
- [ ] **Step 4: Run everything.** `nix develop -c cargo test --workspace --all-features`, then
  `GSETTINGS_BACKEND=memory nix develop -c cargo test -p atlas-app -- --ignored`, then
  `nix develop -c cargo clippy --workspace --all-targets` and `nix develop -c cargo fmt --check`. All pass
  without warnings.
- [ ] **Step 5: Collect the texts.** `git add crates/atlas-app/src/reminder.rs`, as the script only reads tracked
  files, then `nix develop -c po/update.sh`.
- [ ] **Step 6: Look at it.** Play a mixed game and each topic once, in light and dark, wide and narrow.
- [ ] **Step 7: Commit** the changed files and `po/ecumene.pot`: "Remind of a country after a right guess".
