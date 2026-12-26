# Find-the-place game implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A game on the existing map that names a place, waits for a click on it and ends at the first mistake.

**Architecture:** `atlas-core` gains the continent table, the rules and a click lookup, all without GTK. The map
widget gains a "look" that recolours places while the shapes on the graphics card stay as they are. The window
switches between exploring and playing.

**Tech stack:** Rust, GTK 4, libadwaita 1.6, OpenGL through glow. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-26-find-places-game-design.md`

## Global constraints

- `atlas-core` has no GTK. The world file format does not change.
- Reach is 14 px, for places whose largest part is under 28 px on screen.
- Nothing on screen or in accessible labels names a place during a round, apart from the question.
- All interface text goes through `tr` or `trf`.
- Every task ends with these passing, each through `nix develop -c`: `cargo fmt --check`,
  `cargo clippy --workspace --all-features --all-targets -- -D warnings`,
  `cargo test --workspace --all-features`.
- Work on the branch `find-places-game`. End commit messages with the session's attribution line.

## Review focus

- A double-click on a right answer: the second click must not end the game, even where the next question's
  places overlap the one just found (Task 3).
- New map data or a projection change arriving during a round: it waits, and place numbers never shift
  under a running game (Task 6).
- Places on islands shared by two, such as Saint Martin and Sint Maarten: the land under the pointer wins over
  a neighbour within reach (Task 2).
- Long names such as "South Georgia and the South Sandwich Islands" in a 360 px window: readable in full
  (Task 5).
- Saved settings naming an unknown continent: ignored (Task 5).

## Files

| File | Responsibility |
|---|---|
| `atlas-core/src/continents.rs` (new) | which place is in which continent |
| `atlas-core/src/spatial.rs` | what a game click reaches |
| `atlas-core/src/game.rs` (new) | questions, judging, score, score key |
| `atlas-app/src/map/{mod,gl,render,input,colors}.rs` | game appearance and hover outline |
| `atlas-app/src/settings.rs`, schema | last selection and best scores |
| `atlas-app/src/game_ui.rs` (new) | start dialog, top bar, end panel; no rules |
| `atlas-app/src/window/game.rs` (new, `mod game;` in `window.rs`) | entering, playing, leaving |

## Task 1: Continents

**Produces:**

```rust
pub enum Continent { Africa, Antarctica, Asia, Europe, NorthAmerica, Oceania, SouthAmerica } // Copy, Ord, Hash
impl Continent {
    pub const ALL: [Self; 7];
    pub fn id(self) -> &'static str;          // "africa", …, "north-america", "oceania", "south-america"
    pub fn from_id(id: &str) -> Option<Self>;
    pub fn has(self, key: &str) -> bool;      // key as in Place::key
}
/// Each place once, in the world's order.
pub fn places_in(world: &World, chosen: &[Continent]) -> Vec<PlaceId>;
/// A box around the places that lie only in chosen continents, so that Russia does not shrink Europe.
/// Uses `Shape::main_part`. Falls back to all chosen places if there are none.
pub fn view_box(world: &World, chosen: &[Continent]) -> [f32; 4];
```

The table is one `&[&str]` of codes per continent, copied from the spec's lists.
`cargo run -p atlas-core --example list -- assets/world.ecu --ids` prints each code beside its name.

- [ ] Write failing tests in `atlas-core/tests/continents.rs`, on the bundled world:
  - every place is in at least one continent, and every code in the table is a place in the world
    (`Continent::keys(self) -> &'static [&'static str]` gives the table to the test);
  - `places_in` lengths: Africa 60, Antarctica 4, Asia 61, Europe 64, North America 45, Oceania 31,
    South America 15; all seven together 266; Europe with Asia 113, counting shared places once;
  - the places in two continents are exactly RUS TUR KAZ AZE GEO ARM CYP CYN ABK OSS WSB ESB EGY IDN;
  - ids round trip, and `from_id("atlantis")` is `None`;
  - `view_box` for Europe is narrower than half of the globe's width (`2 * Projection::EqualEarth.extent()[0]`)
    and contains Iceland's and Ukraine's `label_at`.
- [ ] Run `cargo test -p atlas-core --test continents`: fails to compile. Implement. Run again: passes.
- [ ] Commit "Sort places by continent".

## Task 2: What a click reaches

**Produces,** in `spatial.rs`:

```rust
pub const REACH_PX: f32 = 14.0;
pub const SMALL_PX: f32 = 28.0;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Click { pub on: Option<PlaceId>, pub reach: Vec<PlaceId> }
impl SpatialIndex {
    /// `scale` is pixels per projected unit. Disputes and conflicts are ignored.
    pub fn click(&self, w: &World, p: Pt, scale: f32, among: impl Fn(PlaceId) -> bool) -> Click;
}
```

A place is in `reach` if it contains `p`, or if `size * scale < SMALL_PX` and it is at most `REACH_PX` away.
Distance is to the real outline (0 inside), not to its box; for places drawn as dots
(`size * scale <= DOT_THRESHOLD_PX`) the distance to `label_at` counts too, whichever is shorter.
`on` is the nearest small place in reach, the smaller one if equally near; otherwise the containing place with
the highest id, which is the one drawn on top. `reach` is sorted by id. A point that is not finite gives
`Click::default()`.

- [ ] Write failing tests with `tiny_world`, all places allowed unless noted:

| Test | Point | Scale | `on` | `reach` |
|---|---|---|---|---|
| inside a small place | `[0.5, 0.5]` | 100 | 1 | 1 |
| beside a small place, on a large one | `[0.7, 0.5]` | 100 | 1 | 0, 1 |
| just out of reach | `[0.76, 0.5]` | 100 | 0 | 0 |
| no longer small when closer | `[0.65, 0.5]` | 200 | 0 | 0 |
| near a dot | `[-1.13, 0.0]` | 100 | 2 | 2 |
| at sea | `[-1.15, 0.0]` | 100 | none | empty |
| disputed and held land | `[0.25, 0.5]` | 1000 | 0 | 0 |
| place 1 not allowed | `[0.5, 0.5]` | 100 | none | empty |
| not finite | `[NaN, 0.0]` | 100 | none | empty |

- [ ] Write a failing test on the bundled world (`tests/world_data.rs`): at scales 100, 1000 and 10000, a
  click at the `label_at` of MAF gives `on` MAF and one at SXM's gives SXM; and a click at VAT's
  `label_at` at scale 1000 has both VAT and ITA in `reach`, or VAT alone if Italy's shape has a hole there.
- [ ] Run `cargo test -p atlas-core`: fails to compile. Implement. Run again: passes.
- [ ] Commit "Find what a game click reaches".

## Task 3: Rules

**Consumes:** `Continent`, `Click`. **Produces,** in `game.rs`:

```rust
pub enum Mode { FindPlaces }                  // id() -> "find-places"
pub enum Prompt { Name(String) }              // later modes add variants
pub struct Question { pub prompt: Prompt, pub answer: PlaceId }
pub enum Mark { Open, Found, Outside, Wrong, Answer }   // Copy, PartialEq
pub enum Verdict { Ignored, Found, Won, Lost { clicked: PlaceId, answer: PlaceId } }
impl Game {
    /// `None` without places. The same seed gives the same order.
    pub fn new(world: &World, places: &[PlaceId], seed: u64) -> Option<Self>;
    pub fn question(&self) -> Option<&Question>;        // None once over
    pub fn judge(&mut self, click: &Click) -> Verdict;
    pub fn found(&self) -> usize;
    pub fn total(&self) -> usize;
    pub fn mark(&self, place: PlaceId) -> Mark;         // Outside if it is not in the game
}
pub fn score_key(mode: Mode, chosen: &[Continent]) -> String;   // "find-places:asia+europe", sorted, no repeats
```

Order: Fisher–Yates with SplitMix64. `judge`, in this order: over → `Ignored`; the answer in `reach` → `Found`
or `Won`; the place found last in `reach`, or `on` already found → `Ignored`; `on` still open → `Lost`; nothing
→ `Ignored`. The rule about the place found last goes beyond the spec: it makes double-clicks safe.

- [ ] Write failing tests:
  - a game over places 0..=3 of `tiny_world` won by clicking each answer: verdicts Found ×3 then Won, every
    place asked once, `found() == total() == 4`, `question()` is `None`;
  - a wrong open place: `Lost` with both ids, marks `Wrong` and `Answer`, `found()` unchanged, and further
    clicks `Ignored`;
  - `on` another place while the answer is in `reach`: `Found`;
  - a found place, and `Click::default()`: `Ignored`, with the question unchanged;
  - a double-click: after finding A, a click with `on` an open B and `reach` [A, B], where neither is asked
    next, is `Ignored`; the same click after finding one more place elsewhere is `Lost`;
  - `mark` is `Outside` for a place left out and `Open`, then `Found`, for one in the game;
  - the same seed gives the same order, and seeds 0..20 give more than one order; no places gives `None`;
  - `score_key` for [Europe, Asia, Europe] equals that for [Asia, Europe]: `"find-places:asia+europe"`.
- [ ] Run `cargo test -p atlas-core game`: fails to compile. Implement. Run again: passes.
- [ ] Commit "Add the rules of the find-the-place game".

## Task 4: Game look of the map

**Consumes:** `Mark`, `SpatialIndex::click`. **Produces,** on `MapView`:

```rust
#[derive(Clone)]
pub struct Look { pub marks: Vec<Mark> /* by place number */, pub playing: bool }
pub fn set_look(&self, look: Option<Look>);   // None: exploring
pub fn clicked(&self) -> Click;               // set before "activated" while there is a look
```

and `Theme::mark(&self, mark: Mark) -> Option<Rgb>`, where `None` keeps the place's own colour (`Open`).

- `Found`: gray without any hue. `Outside`: the sea mixed with a quarter of the first fill.
  `Wrong`: `conflict(0, false, dark)`. `Answer`: the accent.
- `gl.rs`: `Frame` gets `marks: &[Option<RGBA>]`, empty while exploring, and `disputes: bool`. Places are filled
  in their usual order, joining neighbours in the buffer that share a palette; a marked place is filled by
  setting all 8 palette entries to its colour. Without marks the existing path is unchanged.
- With a look: no disputes, conflicts, towns, dispute dots, capital star or labels, except the names of
  `Wrong` and `Answer` places, always shown even for dots. Dots take their mark's colour.
- Hovering, only while `playing`: the place that `click(..).on` gives is outlined in the accent colour (a ring
  for dots) and the cursor is a pointer, if its mark is `Open`; otherwise neither. "hovered" is not emitted.
- With a look, clicks set `clicked()` and emit "activated"; `among` leaves out places marked `Outside`.
- `set_look` clears the selection and hover. `set_atlas` clears the look. The accessible label stays "World map".

- [ ] Write failing tests:
  - `colors.rs`, over `themes()`: `Found` has saturation under 0.02; `Found` and `Outside` differ in lightness by
    at least 15, and `Found` from every fill by `distance` at least as much as the existing sea test demands;
    `mark(Open)` is `None`;
  - `gl.rs`: a pure `fn runs(items: &[Item], marks: &[Option<RGBA>], shown) -> Vec<(Option<RGBA>, Range<u32>)>`
    keeps the order, joins adjoining equal marks, and never joins different ones.
- [ ] Run `cargo test -p atlas-app`: fails to compile. Implement. Run again: passes.
- [ ] Run `cargo run --release -p atlas-app -- --bench-pan` before and after: p95 within 1 ms.
- [ ] Commit "Let the map show a game".

## Task 5: Settings and widgets

**Produces,** in `settings.rs`, with schema keys `game-continents` (`as`, default `[]`) and `best-scores` (`a{su}`,
default `{}`):

```rust
pub fn continents(settings: &gio::Settings) -> Vec<Continent>;       // unknown ids are left out
pub fn set_continents(settings: &gio::Settings, chosen: &[Continent]);
pub fn best(settings: &gio::Settings, key: &str) -> u32;             // 0 if never played
pub fn record(settings: &gio::Settings, key: &str, score: u32);      // only ever raises it
```

and in `game_ui.rs`:

```rust
pub fn choose(parent: &impl IsA<gtk::Widget>, world: &World, settings: &gio::Settings,
              start: impl Fn(Vec<Continent>) + 'static);
pub struct Bar { pub root: adw::HeaderBar, pub quit: gtk::Button, .. }
impl Bar { pub fn show(&self, prompt: &Prompt, found: usize, total: usize); }
pub struct Panel { pub root: gtk::Box, pub again: gtk::Button, pub change: gtk::Button, pub close: gtk::Button, .. }
pub struct Ending { pub mistake: Option<(String, String)> /* clicked, answer */, pub score: usize, pub total: usize,
                    pub best_before: u32 }
impl Panel { pub fn show(&self, ending: &Ending); }
```

- `choose`: an `adw::Dialog` with a check row per continent, ticked as last time. Under them, live: "84 places"
  and "Best: 31" (hidden at 0). "Start" is insensitive with nothing ticked; it saves the selection, closes and
  calls `start`.
- `Bar`: "Quit" on the left, "Find: Mongolia" in the middle, wrapping to two lines instead of being cut off,
  and "12/57" on the right.
- `Panel`: a card at the bottom middle of the map. A mistake: "That was Laos" and "Mongolia is marked on the map".
  A win: "You found every place!". Then "Score: 12 of 57" and "Best: 31", or "New best score!" if
  `score > best_before`. Buttons "Play Again", "Change Continents", "Close".

- [ ] Write failing tests: a pure `fn raise(scores: &mut BTreeMap<String, u32>, key: &str, score: u32) -> bool`
  adds, raises and never lowers, and leaves other keys alone; a pure
  `fn known(ids: &[&str]) -> Vec<Continent>` drops `"atlantis"`; a pure `fn result_lines(&Ending) -> Vec<String>`
  gives the texts above for a loss, a win, a new best and an equalled best (which is not new).
- [ ] Run `cargo test -p atlas-app`: fails to compile. Implement. Run again: passes.
- [ ] Commit "Add the game's settings and widgets".

## Task 6: Playing in the window

**Consumes:** everything above. In `window/game.rs`, `impl Window` with `play(chosen)`, `click_in_game()`,
`leave_game()`, and `is_playing()`, which stays true until the end panel is left for the explorer.
`Window` keeps `game: RefCell<Option<Round>>` (`Round { game: Game, key: String, best_before: u32,
chosen: Vec<Continent>, before: (Camera, Option<Hit>) }`) and `reload_waits: Cell<bool>`.

- A "Play" button with a text label joins the explorer's top bar. It is insensitive until a world is loaded.
- `play`: remembers the camera and the open selection (kept from the first round when playing again), closes
  the pane, hides the explorer's top bar, legend and hover card, shows the game's bar, disables the actions
  `search`, `projection`, `check-updates` and `show-conflicts`, sets the look and flies to `view_box`. The seed
  is `glib::real_time() as u64`.
- `click_in_game`: judges `map.clicked()`. After `Found` or `Won` it records the score at once. After `Lost` it
  flies to the answer's `main_part`. After either end it shows the panel with `playing: false`.
- "Change Continents" opens the dialog over the end panel; dismissing it returns to the panel.
- `leave_game`: undoes all of `play`, including camera and selection. The conflict setting is never written.
- Escape does nothing while `is_playing()`.
- While `is_playing()`: `load` and `finish_check` set `reload_waits` instead of changing the atlas, including
  for work begun before the round; `check_if_due` returns. `leave_game` calls `load` if `reload_waits`.
  A finished download is already on disk by then.

- [ ] Implement. Everything that decides something is tested in Tasks 1 to 5; the rest is checked by hand.
- [ ] Run the app and check, with a screenshot of each state in light and dark style:
  - a round of Europe with Asia lost on purpose: what was found is gray, the rest faded, both names shown;
  - a won round of Antarctica (4 places), then "Best: 4" in the dialog;
  - quit after one right answer: the best score is kept; view, pane and conflict setting are as before;
  - double-clicks on right answers, and on Italy beside the Vatican;
  - Caribbean islands from far away and from close by;
  - Ctrl+F and Escape during a round do nothing, and no name appears on hover;
  - a 360 px wide window with the longest name (temporarily fix the seed or places to reach it);
  - a projection change through `gsettings` during a round takes effect after it.
- [ ] Commit "Add a game of finding places".

## Task 7: Texts

- [ ] README: a line about the game in the feature list. Metainfo: "Test yourself: find places by name, one
  continent or the whole world". `po/update.sh` to refresh `po/ecumene.pot`.
- [ ] In `map/colors.rs`, extend the note on gray: during a game, gray means already found.
- [ ] Run all checks from the constraints, and `nix build`: the settings schema is accepted.
- [ ] Commit "Describe the game".
