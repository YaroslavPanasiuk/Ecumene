# Modes and Timeline Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax.

**Goal:** A switcher between Explore (today) and History, where a timeline on the map chooses the year.

**Architecture:** A new setting `mode` decides with `history-year` which map is shown; `settings::year` stays the only
place that answers this, so loading, games and updates need no change. `mode_ui.rs` builds the switcher, `timeline.rs`
the timeline. Both only write settings; the window reacts to them as it does now.

**Tech Stack:** Rust, GTK 4.14, libadwaita 1.7 (`adw::ToggleGroup`, `adw::BreakpointBin`), gettext.

**Spec:** `docs/superpowers/specs/2026-12-27-three-modes-design.md`, step 2 of "Order of work"

## Global Constraints

- Existing settings, best scores and `practice.json` keep their names and meaning, except that `history-year` now
  means "the last year in History".
- Somebody whose saved map is an old year starts in History with that year. Others start in Explore.
- `atlas-core` stays free of GTK and is not touched. All interface text goes through `tr` or `trf`.
- Works at 360 × 300, in light and dark, by keyboard and screen reader. No CPU use while idle.
- "Play" stays in the top bar until step 3. There is no Learn button yet.
- Tests that open a window run with `GSETTINGS_BACKEND=memory`, inside `nix develop`, in a headless session.
- Work on a branch `modes`. Commit messages follow the repository: one plain sentence.

## Decisions

- The switcher and the timeline never load anything themselves. Changes of year wait 80 ms for another one, so that
  holding an arrow key does not load every map on the way. Changes of mode load at once.
- The timeline lies over the map. As a bar it would resize the map and so move the view when the mode changes.
- The note of the chosen year is in the badge, as now. The timeline shows only the note of another year under the
  pointer, so that the same text is not there twice.
- Time runs from left to right in every language.

## Review Focus

1. The pane is open and somebody steps through the years with the arrow keys: the focus stays on the timeline. (Task 3)
2. An arrow key is held down: the last year appears, and maps on the way are not all loaded. (Task 2)
3. The mode changes while an old map still loads: the map, badge and switcher agree in the end. (Task 1)
4. The file with old maps is missing or damaged while History is saved: the app says so once and shows today. (Task 1)
5. The pane is open in a window of medium width: the timeline has less room than the window and stays readable.
   (Task 2)

## Files

| File | Change |
|---|---|
| `crates/atlas-app/data/…gschema.xml` | new key `mode` |
| `crates/atlas-app/src/settings.rs` | `Mode`, `mode`, `set_mode`, `history_year`; `year` depends on the mode |
| `crates/atlas-app/src/mode_ui.rs` | new: the switcher |
| `crates/atlas-app/src/timeline.rs` | new: the timeline |
| `crates/atlas-app/src/layers_ui.rs` | no choice of year; rows depend on the mode |
| `crates/atlas-app/src/store.rs` | `same_state` |
| `crates/atlas-app/src/window.rs`, `window/game.rs`, `main.rs`, `style.css` | to match |
| `README.md`, metainfo, `po/ecumene.pot` | to match |

---

### Task 1: Modes

**Interfaces, produced:**

- `settings::MODE: &str = "mode"`
- `settings::Mode::{Explore, History}` with `ALL`, `id(self) -> &'static str` (`"explore"`, `"history"`) and
  `from_id(&str) -> Option<Self>`
- `settings::mode(&gio::Settings) -> Mode`, `settings::set_mode(&gio::Settings, Mode)`
- `settings::history_year(&gio::Settings) -> i32`: the last year, or 1914 if there is none that has a map
- `settings::year(&gio::Settings) -> Option<i32>`: as before for its callers; nothing in Explore
- `mode_ui::switcher(settings: &gio::Settings) -> adw::ToggleGroup`
- `layers_ui::rows(mode: Mode) -> Rows`, without `Rows::year`

- [ ] **Step 1: Write the failing tests** in `settings.rs`. `decide` is the pure part of `mode`:

```rust
#[test]
fn the_mode_follows_the_map_of_earlier_versions() {
    assert_eq!(decide("", 0), Mode::Explore);
    assert_eq!(decide("", 1914), Mode::History, "an old map was shown");
    assert_eq!(decide("", 1700), Mode::Explore, "there is no such map");
    assert_eq!(decide("explore", 1914), Mode::Explore, "the year is only remembered");
    assert_eq!(decide("history", 0), Mode::History);
    assert_eq!(decide("learn", 0), Mode::Explore, "of a later version");
}
```

  In `layers_ui.rs`, change `only_rows_that_mean_something_are_there` to `rows(Mode::Explore)` and
  `rows(Mode::History)`.

  In `window/game.rs`, ignored with "needs a display":
  - `modes_show_their_map`: starts in Explore with an empty badge. `win.mode::history`: the badge says 1914 with its
    note, the real rows for lists and areas in the popover are hidden, and Today's Borders is shown. Set
    `history-year` to 117, go to Explore: the badge is empty and the rows are back. Back in History it is 117.
  - `the_last_mode_wins`: History, Explore and History without waiting, then Explore. After the loads the atlas has no
    year, the badge is empty, and the switcher says `explore`.
  - `modes_are_out_of_reach_in_a_game`: during a game, neither switcher is visible and the action `mode` is disabled;
    both are back afterwards. A game about 1914 started in Explore returns to Explore.
- [ ] **Step 2: Run** `cargo test -p atlas-app the_mode`. Expected: does not compile, no `decide`.
- [ ] **Step 3: The setting.** `mode`, type `s`, default `''`, summary "What the window is used for: explore or history;
  empty until it is chosen". `history-year` gets the summary "The last year chosen in History, negative for BC, or 0 for
  none". Implement the interfaces above. `forget_year` becomes `set_mode(Explore)` and keeps the year.
- [ ] **Step 4: The switcher.** An `adw::ToggleGroup` with the toggles `explore` and `history`, bound to the setting in
  both directions. `history` is disabled if `store::has_history()` is false.
- [ ] **Step 5: The window.**
  - One switcher in the middle of the top bar instead of the title. Another in a bottom bar, which only the narrow
    breakpoint makes visible; it hides the one at the top, where the title then is.
  - `show_game` uses `reveal-bottom-bars`, not the visibility that the breakpoint sets.
  - A `gio::SimpleAction` `mode` with a string, Ctrl+1 for `explore` and Ctrl+2 for `history`. It is disabled in games
    with the others, and ignores `history` if there are no old maps.
  - A change of `mode` loads at once, like the list. It closes the pane and keeps the camera.
- [ ] **Step 6: The popover** loses the row "Year". `show_rows` follows `MODE` instead of `YEAR`.
- [ ] **Step 7: Until Task 2** the year can only be changed by the setting. This commit is not released by itself.
- [ ] **Step 8: Run all tests of the app**, also the ignored ones. The existing tests that set `history-year` also set
  the mode. Expected: all pass.
- [ ] **Step 9: Commit** "Switch between today's map and history".

### Task 2: The timeline

**Interfaces, consumed:** `settings::{YEAR, history_year, mode}`, `hover::{year, year_note}`. **Produced:**

- `timeline::Timeline { pub root: adw::BreakpointBin, .. }`, `Timeline::new(settings: &gio::Settings) -> Self`
- `timeline::step(year: i32, by: i32) -> i32`: the year that many stops away, at most the first or last

```
      ┌ 1938 · Before the Second World War ┐            ← only for another year under the pointer
 ●────●────●────●── … ──●────◉────●────●
1250  500  323  AD         1914 1938 1989
 BC   BC   BC   117
```

- [ ] **Step 1: Write the failing tests.** In `timeline.rs`:

```rust
#[test]
fn steps_stop_at_the_ends() {
    assert_eq!([step(1914, 1), step(1914, -1)], [1938, 1880]);
    assert_eq!([step(1989, 1), step(-1250, -1)], [1989, -1250]);
}
```

  In `window/game.rs`, ignored with "needs a display":
  - `the_timeline_chooses_the_year`: hidden in Explore and in games, visible in History. Its stops are the 15 years, and
    the chosen one is active. Activating 1938 sets the setting and, once loaded, the badge. Changing the setting to 800
    moves the active stop. Every stop's accessible name contains its year and note.
  - `only_the_last_year_is_loaded`: 14 steps with the key Right, 10 ms apart, from 1250 BC. The atlas goes from 1250 BC
    to 1989, and `loads` rises by at most 3.
  - `the_timeline_fits_its_room`: at 1200, at 760 with the pane open, and at 360 pixels, no two visible year labels
    overlap and none is cut off. In the last two, only the first, last and chosen years have labels, and the buttons
    for the previous and next year are visible.
- [ ] **Step 2: Run** `cargo test -p atlas-app steps_stop`. Expected: does not compile, no `step`.
- [ ] **Step 3: Build it.** 15 grouped `gtk::ToggleButton`s of equal width, each a dot above its year, over a line that
  joins them. The direction is always left to right.
  - Tab reaches the active stop only. Left and Right choose the previous and next year, Home and End the first and last.
    The focus goes along. These keys do not reach the map.
  - Below 860sp of its own width, not of the window's, the `BreakpointBin` hides the other labels and shows the buttons
    "Previous Year" and "Next Year". They are disabled at the ends.
  - The caption above keeps its room while it is empty, so that nothing moves.
- [ ] **Step 4: Put it on the map,** at the bottom with a margin of 12, with the colours of `.legend`. The legend is
  never shown with old maps, so the two do not meet. `show_layers` shows it in History, except in games.
- [ ] **Step 5: Wait before loading.** A change of `YEAR` loads after 80 ms unless another came, and only in History.
- [ ] **Step 6: Run all tests of the app**, also the ignored ones. Expected: all pass.
- [ ] **Step 7: Commit** "Choose the year on a timeline".

### Task 3: States that go on

**Interfaces, produced:** `store::same_state(id: PlaceId, old: &World, new: &World) -> Option<PlaceId>`: the state of the
same name and the same Wikipedia article (`Past::article`). Nothing for places of today.

- [ ] **Step 1: Write the failing tests.** In `store.rs`, `a_state_goes_on_with_its_name_and_article`: found with both
  the same; not with the same name and another article; not with another name and the same article; not if either world
  is today's. In `atlas-core/tests/history_data.rs`, no two states of one year have the same name and article.

  In `window/game.rs`, ignored with "needs a display":
  - `a_state_stays_selected`: in 1880, select "French Third Republic" and step to 1914: the pane is still open and tells
    about it, and again in 1938. Step to 1989, where there is a "French Fifth Republic" instead: the pane is closed.
  - `the_timeline_keeps_the_keyboard`: with the pane open and the focus on the timeline, two steps with Right. The focus
    is on the active stop each time, whether the pane stayed open or closed.
- [ ] **Step 2: Run** `cargo test -p atlas-app a_state_goes_on`. Expected: does not compile, no `same_state`.
- [ ] **Step 3: Implement `same_state`** and use it in `Window::show` when both maps are of earlier years. Otherwise
  `same_in` stays as it is for the same map, and nothing is kept between today and earlier years.
- [ ] **Step 4: The focus.** When the pane closes, the map takes the focus only if it was in the pane or nowhere. This
  replaces the check for the Layers popover, whose test must still pass.
- [ ] **Step 5: Run all tests of the app**, also the ignored ones. Expected: all pass.
- [ ] **Step 6: Commit** "Keep a state selected from year to year".

### Task 4: Texts and a look at it

- [ ] **Step 1: Texts.** README and metainfo: History has a timeline of its own. Run `po/update.sh`.
- [ ] **Step 2: Check everything** in `nix develop -c`: `cargo fmt --check`, `cargo clippy --workspace --all-features
  --all-targets -- -D warnings`, `cargo test --workspace --all-features`, and the ignored tests.
- [ ] **Step 3: Look at it running** in light and dark: both modes at 1200 × 720; History at 760 with the pane open and
  at 360 × 300; a game started from each mode; the timeline by keyboard only.
- [ ] **Step 4: Measure** as in `docs/performance.md`: a year still appears within a second, and the app uses no CPU
  while History is open and nothing happens.
- [ ] **Step 5: Commit** "Describe the timeline".
