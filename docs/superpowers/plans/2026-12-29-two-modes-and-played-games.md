# Floating Controls, History in Explore, and Games Played Before: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Old maps become a switch in Explore, the games pane keeps a set of the games that were played, and all
controls float on a map that fills the window.

**Architecture:** `Mode` loses `History`, which becomes a setting of its own; `settings::year` still decides alone which
map is loaded. The set of games is a new setting; `Catalog` says which games are the same. `MapView` learns which
edges are covered, so that the map can lie under everything. A small `side.rs` replaces `adw::OverlaySplitView`.

**Tech Stack:** Rust, GTK 4.14, libadwaita 1.7, GSettings, gettext.

**Spec:** `docs/superpowers/specs/2026-12-29-two-modes-and-played-games-design.md`

## Global Constraints

- Existing settings, best scores and `practice.json` keep their names and meaning. `Catalog::key` does not change.
- `atlas-core` stays free of GTK. All interface text goes through `tr` or `trf`.
- Nothing newer than libadwaita 1.7 and GTK 4.14.
- Works at 360 × 300, in light and dark, by keyboard and screen reader. No CPU use while idle.
- Map colours, the font, and following the desktop's accent and style stay as they are.
- Work on a branch `floating-controls` made from `subdivisions`. Commit messages: one plain sentence, as in the
  repository, with the attribution line.
- Tests that open a window are `#[ignore = "needs a display"]` and run in a headless session with
  `GSETTINGS_BACKEND=memory`, never in the user's own session or settings.

Commands, all inside `nix develop`:

- **Unit:** `cargo test -p atlas-core -p atlas-app --all-features`
- **Window:** `GSETTINGS_BACKEND=memory cargo test -p atlas-app -- --ignored <name>` in a headless session
- **Lint:** `cargo fmt --check && cargo clippy --workspace --all-features --all-targets -- -D warnings`

Every task ends with Unit, all Window tests and Lint passing, then a commit.

## Decisions

- The History switch is a toggle button in the accent colour while on, not a sliding switch, so that it can be only an
  icon in narrow windows.
- A year is explained by a `gtk::Stack` with a page for every year. It is as high as its highest page, so the timeline
  never changes its height while years are pointed at.
- The best score keeps lives apart even in games that repeat, where they mean nothing. The set must not, so it has a
  key of its own. The entry shows the best score of the settings that were played last.
- The set also remembers ready-made games, but never shows them. This keeps loading old settings simple.
- What covers the bottom counts for fitting the world: the highest of the timeline, switcher, legend and progress panel.
  During a game what is covered is measured once, when it begins, so a long explanation does not move the map.
- In wide windows the side pane ends above the timeline. In narrow ones it is as wide as the window, between the top
  buttons and the switcher.
- The year of a game on an old map is in the card of the question, below it. The year label on the map goes away then.
- Icons are bundled, as themes do not all have a flag, a mountain or layers.

## Review Focus

1. Settings from before: mode `history`, no mode but a year, `learn` with a year, and a last game: each leads to the
   right mode, switch, year and set, once. (Tasks 1 and 4)
2. History is switched quickly, or Learn is opened, while a year is loading: the last choice wins. (Task 1)
3. A played game whose map is missing or whose mistakes are all learnt: hidden, and there again later. (Task 4)
4. The pane or timeline opens while the map is zoomed in, or a game ends in another window size: the same place stays
   in view, and a world that was fully zoomed out still fits. (Task 5)
5. Long names, both flags, lives and a time limit in the game card at 360 × 300: nothing is cut off or covers the
   controls. (Task 7)

## Files

| File | Change |
|---|---|
| `atlas-app/data/*.gschema.xml` | settings `history` and `played-games` |
| `atlas-app/src/settings.rs` | two modes, `history`, the set, `migrate` |
| `atlas-app/src/mode_ui.rs` | two modes, the History button |
| `atlas-app/src/layers_ui.rs` | rows follow the year and not the mode |
| `atlas-app/src/timeline.rs` | the heading of the year |
| `atlas-core/src/ready.rs`, `setup.rs` | without Europe; `same_game` |
| `atlas-app/src/played.rs` (new) | the entries of the set as rows |
| `atlas-app/src/learn_ui.rs` | the new groups |
| `atlas-app/src/map/camera.rs`, `mod.rs`, `input.rs` | covered edges |
| `atlas-app/src/side.rs` (new) | the floating side pane |
| `atlas-app/src/game_ui.rs` | the game card |
| `atlas-app/src/progress_ui.rs` | the legend as one bar |
| `atlas-app/src/window.rs`, `window/game.rs`, `style.css` | putting it together |
| `atlas-app/src/year_badge.rs` | removed in Task 7 |
| `atlas-app/data/icons/`, `build.rs` | bundled icons |

---

### Task 1: History is a switch in Explore

**Files:** schema, `settings.rs`, `mode_ui.rs`, `layers_ui.rs`, `main.rs`, `window.rs`; tests there and in `window/game.rs`

**Produces:**
- `enum Mode { Explore, Learn }`
- `pub const HISTORY: &str = "history"` (type `b`, default false)
- `pub fn migrate(settings: &gio::Settings)`, called once in `Window::build` right after `settings::open()`
- `pub fn is_history(settings: &gio::Settings) -> bool`: Explore with the switch on
- `pub fn set_history(settings: &gio::Settings, on: bool)`
- `year()` keeps its signature and is `is_history(..).then(..)`
- `mode_ui::history_button(settings: &gio::Settings) -> gtk::ToggleButton`
- `layers_ui::rows(is_old: bool) -> Rows`

- [ ] **Step 1: Write failing unit tests** in `settings.rs`, with a memory backend

```rust
#[test]
fn history_from_before_becomes_a_switch() {
    for (id, year, expected, is_on) in [
        ("", 0, Mode::Explore, false),
        ("", 1914, Mode::Explore, true),
        ("", 1700, Mode::Explore, false),
        ("explore", 1914, Mode::Explore, false),
        ("history", 0, Mode::Explore, true),
        ("learn", 1914, Mode::Learn, false),
        ("nonsense", 0, Mode::Explore, false),
    ] {
        let settings = open_in(Some(&gio::memory_settings_backend_new()));
        settings.set_string(MODE, id).unwrap();
        settings.set_int(YEAR, year).unwrap();
        migrate(&settings);
        assert_eq!((mode(&settings), settings.boolean(HISTORY)), (expected, is_on), "{id} {year}");
    }
}
```

Also `migrating_twice_changes_nothing`: after `migrate`, turn the switch
off with year 1914 saved, `migrate` again, and it is still off. And `history_waits_while_learning`: with the switch on
and mode Learn, `year()` is `None`; back in Explore it is `Some(1914)`.

- [ ] **Step 2: Run Unit.** Expected: does not compile, `migrate` is missing.
- [ ] **Step 3: Implement the settings.** `migrate` does something only while `user_value(HISTORY)` is `None`, and
  always writes a value then. It also changes the saved mode `history` to `explore`.
- [ ] **Step 4: Connect the window.** The button (label "History", tooltip "Show Maps of Earlier Years") is an overlay
  child at the top left, bound to `HISTORY`, insensitive without `store::has_history()`, and hidden in Learn and in
  games like Layers. Changing `HISTORY` does what changing `MODE` does now: calls off a starting game, closes the pane,
  updates layers and loads. `load_year_soon`, `show_layers` and `layers_ui::show_rows` use `is_history`. A map that
  cannot be opened calls `set_history(false)`.
- [ ] **Step 5: Shortcuts.** Ctrl+1 `win.mode::explore`, Ctrl+2 `win.mode::learn`, Ctrl+H `win.history`, a stateful
  action from `settings.create_action(HISTORY)`, enabled only when the button is shown and sensitive.
- [ ] **Step 6: Update the window tests.** Where they set the mode `history`, they turn the switch on. Add to
  `modes_show_their_map`: History on, Learn, Explore shows AD 117 again with the switch still on. Change
  `the_last_mode_wins` to toggle the switch on, off, on, then open Learn at once: today's map is shown, and the switch
  is on.
- [ ] **Step 7: Run Unit, Window, Lint, then commit** "Make History a switch in Explore".

### Task 2: The timeline always tells the year

**Files:** `timeline.rs`, `year_badge.rs`, `window.rs`, `style.css`; tests there and in `window/game.rs`

**Produces:** `Timeline::explained(&self) -> String` for tests: the text of the visible page. `YearBadge::show(&self,
shown: Option<i32>)`, called with a year only during a game.

- [ ] **Step 1: Change the tests.** In `the_timeline_chooses_the_year`, `explained()` is, in this order:
  `"1914 Before the First World War"` at first; `"1938 Before the Second World War"` while pointing at 1938; the 1914
  text after leaving, and while pointing at 1914; and after choosing 1650,
  `"1650 After the Thirty Years' War · Borders are estimates"`. New test `the_heading_does_not_move`: at widths 1200 and
  360, the height of `timeline.root` is the same for every year pointed at. In `modes_show_their_map` the badge's text
  is empty in History. Tests that wait for the badge outside games wait for `w.atlas` to have the year instead.
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.** Replace `caption` with a `gtk::Stack` (`vhomogeneous`, no transition) of one wrapping,
  centred label per year. Its attributes: the year bold and 1.4 times as large, the note normal, " · Borders are
  estimates" at 60 % opacity, only for years before `GOOD_BORDERS`. `explain(Some(year))` shows that page and
  `explain(None)` that of the chosen year.
- [ ] **Step 4: Fix the line.** `style.css`: `linear-gradient(alpha(currentColor, 0.35), alpha(currentColor, 0.35))`.
  Add the window test `the_style_has_no_errors`: load `style.css` into a `CssProvider` whose `parsing-error` handler
  collects messages; there are none.
- [ ] **Step 5: Run Unit, Window, Lint, then commit** "Always tell the year on the timeline".

### Task 3: Which games are the same

**Files:** `atlas-core/src/setup.rs`, `ready.rs`; `atlas-core/tests/setup.rs`; `atlas-app/src/learn_ui.rs`, `progress_ui.rs`

**Produces:**
- `Ready::{Mistakes, World, Flags, Capitals}`; `Ready::ALL` has four
- `Catalog::same_game(&self, a: &Setup, b: &Setup) -> bool`
- `Catalog::is_ready_made(&self, setup: &Setup) -> bool`: the same game as one of `Ready::ALL`

- [ ] **Step 1: Write failing tests** in `atlas-core/tests/setup.rs`, on `Catalog::new(&world())`, with
  `europe = Setup { continents: vec![Continent::Europe], ..Ready::Flags.setup() }`

```rust
#[test]
fn choices_that_mean_nothing_make_no_other_game() {
    // ... catalog and europe as above
    let limited = Setup { limit: Some(100_000), ..europe.clone() };
    assert!(catalog.same_game(&europe, &limited), "all are asked anyway");
    let repeat = |lives| Setup { repeat: true, lives, ..europe.clone() };
    assert!(catalog.same_game(&repeat(Some(1)), &repeat(None)), "lives mean nothing there");
    let mistakes = |repeat| Setup { pick: Pick::Mistakes, repeat, ..europe.clone() };
    assert!(catalog.same_game(&mistakes(false), &mistakes(true)), "they always repeat");
    for other in [
        Setup { lives: Some(3), ..europe.clone() },
        Setup { seconds: Some(10), ..europe.clone() },
        Setup { gray_out: false, ..europe.clone() },
        Setup { list: CountryList::UnMembers, ..europe.clone() },
        Setup { year: Some(1914), ..europe.clone() },
    ] {
        assert!(!catalog.same_game(&europe, &other), "{other:?}");
    }
    assert!(catalog.is_ready_made(&Ready::Flags.setup()) && !catalog.is_ready_made(&europe));
}
```

- [ ] **Step 2: Run** `cargo test -p atlas-core --all-features`. Expected: does not compile.
- [ ] **Step 3: Implement.** Both setups with a different `year` are never the same. Otherwise compare `key()` after
  setting `lives: Some(1)` if `repeats()`, and `repeat: false` if `pick` is `Mistakes`.
- [ ] **Step 4: Remove `Ready::Europe`** and its row. Tests that used it build the setup from `Ready::World`; the key
  `find-places:europe:iso-3166` is still tested. "Play Europe" on the map in Learn still works.
- [ ] **Step 5: Run Unit, Window, Lint, then commit** "Tell which games are the same, and drop the quiz about Europe".

### Task 4: Games played before

**Files:** schema, `settings.rs`, `played.rs` (new), `learn_ui.rs`, `game_menu.rs`, `window/game.rs`, `data/icons/`, `build.rs`,
`main.rs`, `style.css`

**Consumes:** `same_game`, `is_ready_made`, `migrate`.

**Produces:**
- Setting `played-games`, type `aa{sv}`, newest first. The names in each are those of `SavedGame`'s fields.
- `settings::played(&gio::Settings) -> Vec<Setup>` and `settings::set_played(&gio::Settings, &[Setup])`
- `played::add(played: Vec<Setup>, setup: &Setup, catalogs: &Catalogs) -> Vec<Setup>`
- `played::shown(played: &[Setup], catalogs: &Catalogs, progress: &Progress) -> Vec<Setup>`
- `learn_ui::describe(catalog: &Catalog, setup: &Setup) -> (String, String)`: title and subtitle
- `learn_ui::Choice::{Ready(Ready), Again(Setup), Edit(Setup), Remove(Setup), Custom}`, now `Clone` and not `Copy`
- `game_ui::icon_of(topic: Topic) -> &'static str`: `ecumene-pin-symbolic`, `ecumene-flag-symbolic`,
  `ecumene-star-symbolic` or `ecumene-mountain-symbolic`

- [ ] **Step 1: Write failing unit tests**
  - `settings.rs`: `played_games_survive_saving` (three setups, one with every field unlike the default, in order);
    `a_damaged_entry_is_skipped` (an entry without topics and one with a wrong type between two good ones: two remain);
    extend the migration test: a last game becomes the only entry, none gives an empty set, and emptying the set and
    migrating again leaves it empty.
  - `played.rs`: `playing_again_moves_to_the_top` (A, B, then A with a limit above the number of questions gives
    `[A', B]`); `ready_made_games_are_not_shown`; `a_game_without_questions_is_hidden` (a game of mistakes with no
    mistakes, and one of a year without a map, are missing from `shown` and still in the set).
  - `learn_ui.rs`: `different_games_read_differently`: for flags of Europe, each of 3 lives, 10 seconds, UN members,
    mistakes only, places that stay coloured, and rivers with and without `famous` gives another `describe`.
    `describe` of flags, Europe, 3 lives is `("Flag · Europe", "3 lives")`; with UN members the subtitle is
    `"UN Members · 3 lives"`. The word for `famous: false` is "Also less known places".
- [ ] **Step 2: Run Unit.** Expected: does not compile.
- [ ] **Step 3: Implement settings and `played.rs`.** An entry is skipped if a field is missing or has another type, or
  if no topic is known. `migrate` seeds the set from `last_game` while `played-games` has no user value, and always
  writes one. `shown` uses the present `is_playable`, which moves here.
- [ ] **Step 4: Add to the set in `begin_game`,** once the game exists, whatever started it. `set_game` stays: it is what
  Custom Game opens with.
- [ ] **Step 5: Bundle icons.** Draw five 16 × 16 symbolic SVGs, the four above and `ecumene-layers-symbolic`, in
  `data/icons/scalable/actions/`. `build.rs` runs `glib-compile-resources`; `main.rs` registers the bundle and adds its
  path to the display's `gtk::IconTheme`.
- [ ] **Step 6: Build the rows.** Groups in order: Practise Mistakes; World, Flags, Capitals; "Played Before"; Custom
  Game. Each game has its icon at the start and the best score at the end, dimmed, with "Best: {}" as tooltip and
  accessible label. Entries also have flat buttons "Change and Play…" (`document-edit-symbolic`) and "Remove from List"
  (`window-close-symbolic`). Rows are at least 44 px high. From six entries on, five are shown and a row "Show All ({})"
  shows the rest until the window closes. After removing one, the focus goes to the next entry, or to Custom Game.
  "Change and Play…" calls `game_menu::present` with that setup.
- [ ] **Step 7: Window tests.** Replace those about `Last`: playing Flags of Europe, leaving, and playing it again gives
  one entry; playing World adds none; clicking an entry starts exactly that setup; removing it keeps
  `settings::best`; with seven entries, five and "Show All (7)" are there, and all seven after a click; nothing played
  hides the heading.
- [ ] **Step 8: Run Unit, Window, Lint, then commit** "Offer the games that were played before".

### Task 5: The map knows what covers it

**Files:** `map/camera.rs`, `map/mod.rs`, `map/input.rs`

**Produces:**

```rust
/// How many pixels of each edge are covered.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Covered { pub top: f32, pub right: f32, pub bottom: f32, pub left: f32 }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen { pub size: (f32, f32), pub covered: Covered }
```

`Camera::{fit, zoom, into_projection, zoom_at, pan, frame, shows}` take a `Screen` instead of `size`; `to_screen` and
`to_world` keep `size`, so nothing that draws changes. `Camera::settle(self, from: Screen, to: Screen) -> Camera`.
`MapView::set_covered(&self, covered: Covered)` and `MapView::screen(&self) -> Screen`.

- [ ] **Step 1: Write failing tests** in `camera.rs`, with `SIZE` 1200 × 700 and
  `Covered { top: 58.0, right: 360.0, bottom: 110.0, left: 0.0 }`. For every projection:
  - `the_globe_fits_between_what_covers_it`: after `fit`, all four corners of `extent()` are inside the free part.
  - `a_framed_box_is_in_the_middle_of_the_free_part`: the middle of a small box is at (420, 324) within 1 px.
  - `panning_reaches_every_edge`: zoomed in 5 times and panned far each way, the edge of the globe reaches the edge of
    the free part, and is not further in than 1 px.
  - `a_whole_globe_stays_whole`: `settle` from nothing covered to this and back equals `fit` each time; zoomed in 5
    times, `settle` keeps the scale, and the middle moves only as far as `clamp` needs.
  - `shows` is false for a box under the right edge.
  - Existing tests pass with `Covered::default()`, unchanged in their numbers.
- [ ] **Step 2: Run Unit.** Expected: does not compile.
- [ ] **Step 3: Implement.** `Camera::center` stays the middle of the whole window, so the free part's middle is that
  plus a shift of `((left - right) / 2, (top - bottom) / 2)` pixels. `fit_scale` uses the free size, at least 1 px.
  `clamp`, along each axis with `shift` in projected units (y points up) and `free` in pixels:

```rust
let room = (max - free / 2.0 / self.scale).max(0.0);
let middle = self.center[axis] + shift; // what is in the middle of the free part
self.center[axis] = middle.clamp(-room, room) - shift;
```

- [ ] **Step 4: Use it in `MapView`.** `set_covered` and `size_allocate` both go through `settle`, and `settle` returns
  `fit` if the zoom was below 1.01. `set_covered` stops nothing that is flying, as `fly_to` reads the screen on every
  step. Zooming with keys is around the middle of the free part.
- [ ] **Step 5: Run Unit, Window, Lint, then commit** "Let the map keep clear of what covers it".

### Task 6: The side pane floats

**Files:** `side.rs` (new), `window.rs`, `window/game.rs`, `learn_ui.rs`, `pane_view.rs`, `style.css`

**Consumes:** `set_covered`.

**Produces:** `Side { pub root: gtk::Revealer }` with `new(content: &gtk::Widget) -> Rc<Side>`, `set_open(bool)`,
`is_open() -> bool`, `set_narrow(bool)`, `is_narrow() -> bool`, `connect_changed(impl Fn(&Side) + 'static)`. And
`Window::clear_map(&self)`, which tells the map what covers it.

- [ ] **Step 1: Change the tests.** `split.shows_sidebar`, `is_collapsed` and `set_collapsed` become `side.is_open`,
  `is_narrow` and `set_narrow`. New test `the_pane_covers_no_control`: at 1280 × 720 and 360 × 300, with details of a
  state in History open, the bounds of the pane do not meet those of the timeline, History, Layers or the switcher. New
  test `the_world_moves_beside_the_pane`: with the whole world shown at 1280 × 720, opening details leaves the middle of
  the world left of the pane's edge, and closing them gives the first camera back.
- [ ] **Step 2: Run them.** Expected: does not compile.
- [ ] **Step 3: Implement.** The revealer slides in from the right in 200 ms, is an overlay child, and holds a card of
  340 px. Wide: at the right, 12 px from the edge, below the top controls and above the timeline. Narrow: as wide as the
  window less 12 px each side. A closed pane takes no focus and no clicks. What `connect_show_sidebar_notify` and
  `connect_collapsed_notify` do now moves to `connect_changed`. Swipes and the click beside the pane in narrow windows
  go away; Escape and the close button stay.
- [ ] **Step 4: Measure in `clear_map`,** called from `arrange` and when the map gets another size, but not during a game:
  `top` is the lowest edge of the top controls, `bottom` the highest of timeline, switcher, legend and progress panel
  that are visible, `right` the pane if it is open and wide, each plus 12 px. Heights come from `measure`, not from the
  last layout.
- [ ] **Step 5: Run Unit, Window, Lint, then commit** "Let the side pane float".

### Task 7: No top bar, and a pop-up for the question

**Files:** `window.rs`, `window/game.rs`, `game_ui.rs`, `mode_ui.rs`, `year_badge.rs` (removed), `style.css`, `README.md`

**Produces:** `game_ui::Bar { pub quit: gtk::Button, pub card: gtk::Box, pub status: gtk::Box, .. }`, three overlay
children of their own, with `begin(&self, has_flags: bool, has_limit: bool,
has_lives: bool, year: Option<i32>)` and, for tests, `year_text(&self) -> String`.

- [ ] **Step 1: Write failing tests**
  - `controls_do_not_overlap`: at 1280 × 720, 721 × 500 and 360 × 300, in Explore, History and Learn, no two visible
    controls among search, History, switcher, Layers or Games, menu, timeline and legend meet, and all are inside the
    window. If the legend and timeline would meet, the legend is above the timeline.
  - `the_game_card_fits`: at 360 × 300, with a mistake that shows both flags, the longest country name, 3 lives and a time
    limit, the card, Quit and status are inside the window, do not meet, and no label is ellipsized.
  - `flags_are_large`: the flag of a question is 120 px high at 1280 × 720 and 72 px in a narrow window, unless it is
    wider than twice that, and both flags of a mistake have the same height as each other.
  - `the_map_does_not_move_when_a_mistake_is_explained`: the map's size and what is covered are the same before and after.
  - The test of the badge reads `year_text()`: `"1914"`, and `"AD 117 · Borders are estimates"`, and never the note.
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Remove the bars.** `adw::ToolbarView` goes away; the overlay is the window's content. Top left: search and
  History. Top right: Layers and the main menu. These are separate overlay children, so that the map between them can be
  clicked. One switcher in a `gtk::WindowHandle` with 12 px around it, at the top centre; below 720sp a breakpoint moves
  it to the bottom and the timeline above it. In narrow windows History and Layers show only their icons,
  `document-open-recent-symbolic` and `ecumene-layers-symbolic`, and keep their names for screen readers.
- [ ] **Step 4: Menu.** Add "_Quit" (`window.close`) as the last item. Ctrl+W and Ctrl+Q stay.
- [ ] **Step 5: The question pops up.** A card at the top centre, 12 px from the edge, at most 560 px wide, holds the
  question or flag, the year below it, and the time left as a bar along its bottom edge. Quit floats at the top left, and
  lives, count and time in a small card at the top right. In narrow windows the card is below these two. A question's
  flag is 120 px high, in narrow windows 72 px, and at most twice as wide. `begin` measures the card for `clear_map`.
- [ ] **Step 6: README.** Describe the History switch, "Played Before", and that the window has no top bar and closes
  with Ctrl+W.
- [ ] **Step 7: Run Unit, Window, Lint, then commit** "Let all controls float on the map".

### Task 8: One look

**Files:** `style.css`, `progress_ui.rs`, `legend.rs`, `hover_card.rs`, `game_ui.rs`, `layers_ui.rs`, `po/ecumene.pot`,
`data/*.metainfo.xml`

- [ ] **Step 1: Write failing tests** in `progress_ui.rs`: `counts()` still gives four numbers in the order of
  `Step::ALL`, and the panel has two drawings, "Not asked" and one bar, and not four.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: One class `floating`** for the buttons, switcher, timeline, legend, progress panel, hover card, game card,
  result and side pane: `background: var(--popover-bg-color)`, `color: var(--popover-fg-color)`,
  `border-radius: 12px`, `box-shadow: 0 1px 6px rgb(0 0 0 / 25%)`. Buttons are 36 px high. Hovering and pressing mix in
  12 % of the text colour; History, while on, has `--accent-bg-color` and `--accent-fg-color`. Remove what this
  replaces: `.hover-card`, `.result`, `.legend` and `.timeline` keep only their padding, `.year` and `.over-map` go.
- [ ] **Step 4: The legend in Learn.** A swatch for "Not asked" with its count, then one bar over all asked levels in the
  colours of `Theme::level`, with "Practise", "Learning" and "Known" and their counts below their parts of it.
- [ ] **Step 5: Look at it.** Take pictures of Explore, History, Learn with seven played games, a game, and details, in
  light and dark, at 1280 × 720 and 360 × 300, with settings and data folders of their own. Check: the line behind the
  dots is there, nothing shines through, and shadows and corners are the same everywhere. Show them to the owner.
- [ ] **Step 6: Performance.** `cargo run --release -p atlas-app -- --bench-pan` in the headless session before Task 5 and
  now: no slower than 10 %. Idle, the app uses no CPU.
- [ ] **Step 7: Texts.** Run `po/update.sh`; update the app's description where it speaks of modes.
- [ ] **Step 8: Run Unit, Window, Lint, then commit** "Give everything on the map one look".
