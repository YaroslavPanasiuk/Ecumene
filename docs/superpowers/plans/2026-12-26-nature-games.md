# Nature Games Implementation Plan (step 2 of the game modes)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Games about nine groups of natural places (seas, bays, straits, lakes, rivers, peaks, ranges, deserts, famous places), alone or mixed with countries.

**Architecture:** The world file gets a fifth section with what games need about each feature: its outline, continents and what it is part of. The rules, clicks and marks work on a `Thing`, which is a place or a feature. The map draws features in a game from their marks, and not from the layers of the explorer.

**Tech Stack:** Rust 2024, GTK 4.14, libadwaita 1.7, postcard + zstd, geo, rstar, glow, GSettings, gettext.

**Spec:** `docs/superpowers/specs/2026-12-26-game-modes-design.md`, step 2 of "Order of work". Old maps have [a plan of their own](2026-12-26-old-map-games.md).

## Global Constraints

- `atlas-core` stays free of GTK. All interface text goes through `tr` or `trf`.
- `FORMAT_VERSION` stays 1. The first four sections keep their exact bytes; a missing or unknown fifth section is not an error.
- Record keys that exist today stay valid, byte for byte.
- Famous means ranks 0 to 3. Features without a name are never asked.
- Reach: 14 pixels (`REACH_PX`) for rivers, markers and areas under 28 pixels (`SMALL_PX`).
- No names are shown during a game. Red only ever means a mistake.
- The data file stays under 15 MB, and panning at 60 frames per second with all groups in play.
- `crates/atlas-app/src/updater.rs` has changes by the owner that are not committed. Do not edit, stage or
  revert it. Stage files by name, never with `git add -A`.
- Run commands inside `nix develop`. Every task ends with `cargo fmt --check` and
  `cargo clippy --workspace --all-features --all-targets -- -D warnings` without complaints.
- Commit messages follow the log ("Set up a game in one menu") and end with
  `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. Lake Baikal is asked in a game about Europe because Russia is also in Europe: it must be in Asia only. (Task 2)
2. The Adriatic is clicked when the Mediterranean is asked: right. The reverse is a mistake. (Task 3)
3. A river is asked and the player clicks the country beside it: nothing happens. (Task 3)
4. Data downloaded last month has no fifth section: the nature games still work, with the outlines of the bundled file. (Task 1)
5. Two rivers named Colorado are both in the game: either is right, and only the one asked turns gray. (Task 3)

## Files

| File | Change |
|---|---|
| `crates/atlas-core/src/geography.rs` | `Group`, `Play` |
| `crates/atlas-core/src/{format,model,reproject,continents}.rs` | the fifth section, its checks and projection; continents as a set |
| `crates/atlas-core/src/thing.rs` | new: `Thing`, and clicks on features |
| `crates/atlas-core/src/{setup,game,spatial}.rs` | nature in the catalog, rules and clicks |
| `crates/atlas-build/src/geography.rs`, `data/geography.toml` | outlines, continents, parts |
| `crates/atlas-app/src/store.rs`, `window.rs` | fills in a missing section |
| `crates/atlas-app/src/map/{mod,gl,render,features,input,colors}.rs` | draws and aims at features in a game |
| `crates/atlas-app/src/{game_menu,game_ui,settings}.rs`, `window/game.rs`, schema | menu, question, result |

---

### Task 1: What games need to know about a feature

**Files:** Modify `crates/atlas-core/src/{geography,format,model,reproject,continents,fixtures}.rs`, `crates/atlas-app/src/{store,window}.rs`.

**Interfaces — Produces:**

```rust
// geography.rs
pub enum Group { Seas, Bays, Straits, Lakes, Rivers, Peaks, Ranges, Deserts, FamousPlaces } // Copy, Eq, Hash, Ord
impl Group { pub const ALL: [Self; 9]; pub fn id(self) -> &'static str; pub fn from_id(&str) -> Option<Self> }
// ids: "seas", "bays", "straits", "lakes", "rivers", "peaks", "ranges", "deserts", "famous-places"
impl Kind { pub fn group(self) -> Group }   // Ocean, Sea → Seas; Gulf, Bay → Bays; Lake, Reservoir → Lakes;
                                            // Canyon, Waterfall, Cape, Island, Sight → FamousPlaces
pub const FAMOUS_RANK: u8 = 3;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Play {
    /// Only for features whose form is `Name`; empty for all others.
    pub outline: [Vec<Polygon>; 3],
    pub continents: Vec<Continent>,          // stored by number; Continent derives Serialize, Deserialize
    pub part_of: Option<FeatureId>,
}
pub struct Feature { /* as now */ #[serde(skip)] pub play: Option<Play> }
impl Feature { pub fn areas(&self, lod: usize) -> &[Polygon] } // the lake or the outline, else empty

// store.rs
/// Takes over `play` by feature key from the bundled file where the data has none.
pub fn with_play(world: World, bundled: &[u8]) -> World;
```

- [ ] **Step 1: Write failing tests.**
  - `format.rs`: `round_trip` with `play` set on the fixtures; `files_from_before_nature_games_can_be_read`
    (`sections(&bytes, 4)` gives the same world with every `play` `None`); a fifth section of `0xff`, one with
    another length than `features`, and one whose `part_of` is out of range or forms a circle each give
    `play: None` for all, with places and features intact. Add the end of section 4 to `fine` in
    `truncated_is_corrupt_not_panic`.
  - `format.rs`: `the_first_four_sections_do_not_change`: `sections(&encode(&w), 4)` is equal with and
    without `play`.
  - `reproject.rs`: an outline moves like a lake does, and long edges are split.
  - `geography.rs`: ids round-trip; every `Kind` has the group above.
  - `store.rs`: `with_play` fills by key when features are in another order; a feature the bundled file
    lacks stays `None`; data with its own `play` is untouched and the bundled bytes are not decoded (pass
    `b"broken"`).
- [ ] **Step 2:** `cargo test -p atlas-core -p atlas-app` fails to compile.
- [ ] **Step 3: Implement.** The section is a `Vec<Play>` as long as `features`. `World::validate` stays as
  it is; broken `play` is dropped in `decode`, as for features. Call `with_play` in `store::load` after
  `load_best`, and in `window.rs` where `Outcome::Updated` becomes an `Atlas`, so that `updater.rs` is not touched.
- [ ] **Step 4:** The same command passes. Commit "Keep what games need about natural places".

### Task 2: Outlines, continents and parts from the sources

**Files:** Modify `crates/atlas-build/src/geography.rs`, `data/geography.toml`, `crates/atlas-core/tests/world_data.rs`, `assets/world.ecu`.

**Interfaces — Consumes:** `Play`. **Produces:** `world.ecu` with `play` on every feature.
`geography::build(places: &[Place]) -> Result<Vec<Feature>>`; both callers (`world.rs`, `main.rs`) have the places.

Continents come from the seven records of class `Continent` in the regions file, which divide Russia, Türkiye
and Kazakhstan. They lack islands, so:

- Land features: sample every vertex. A vertex inside a continent's outline counts for it. Otherwise it
  counts for the continent of the place it is in, by `Continent::has`; if that place has several, or there is
  none, for the nearest outline. A continent needs a twentieth of the vertices.
- Seas, bays and straits: every continent whose outline or place comes within 0.3 degrees of a vertex.
- A `continents = ["asia"]` in a `[[change]]` or `[[place]]` replaces the result.

Parts are kept by hand as `[parts]`, whole → list of parts, such as
`"Mediterranean Sea" = ["Adriatic Sea", "Aegean Sea", "Ionian Sea", "Tyrrhenian Sea", "Ligurian Sea", "Balearic Sea", "Alboran Sea", "Sea of Crete"]`.
Each name must match exactly one sea, bay or strait. A part has one direct whole; chains are allowed
(Gulf of Venice → Adriatic → Mediterranean). Go through all 192 seas, bays and straits. The oceans own their
seas. The Pacific and Atlantic are two features each, so a sea that reaches both halves belongs to the one
with most of it.

- [ ] **Step 1: Write failing unit tests** with small squares: a lake inside one continent; a river with 1 of
  30 vertices in another continent (left out) and with 3 of 30 (in both); an island outside every outline; a
  sea between two continents; the override; `[parts]` with an unknown name, a name twice and a circle, each an
  error that names it.
- [ ] **Step 2: Write failing tests over the real file** in `world_data.rs`:

```rust
#[test]
fn games_know_every_named_feature() {
    // Named features per group, with ranks 0 to 3 and in all, from the design:
    // Seas (50, 69), Bays (18, 90), Straits (6, 33), Lakes (85, 328), Rivers (77, 341),
    // Peaks (50, 276), Ranges (75, 219), Deserts (17, 57), FamousPlaces (32, 51).
    // Each has play with at least one continent. Each with Form::Name has an outline at level 2.
}
#[test]
fn features_are_where_people_expect_them() {
    // Lake Baikal [Asia]; Danube [Europe]; Nile [Africa]; Mount Elbrus has Europe;
    // Mediterranean Sea [Africa, Asia, Europe]; Mount Kilimanjaro [Africa]; Amazon [SouthAmerica].
}
#[test]
fn outlines_are_sound_in_every_projection() { /* into_projection for all 8, then validate() */ }
```

- [ ] **Step 3:** Implement. Outlines go through `build_shapes` as they already do; keep `shape.lods`
  instead of dropping them.
- [ ] **Step 4:** `cargo run --release -p atlas-build -- geography --into assets/world.ecu`. Print each
  feature with its continents and whole, and read the list through; fix by hand in `geography.toml`.
- [ ] **Step 5:** `cargo test -p atlas-core -p atlas-build` and
  `cargo test --release -p atlas-build -- --ignored the_real_list` pass, and `assets/world.ecu` is under 15 MB.
  Commit "Add outlines and continents of natural places".

### Task 3: Rules and clicks

**Files:** Create `crates/atlas-core/src/thing.rs`. Modify `crates/atlas-core/src/{setup,game,spatial,lib}.rs`, `crates/atlas-core/tests/setup.rs`.

**Interfaces — Produces:**

```rust
pub enum Thing { Place(PlaceId), Feature(FeatureId) }                  // Copy, Eq, Hash, Ord
pub enum Topic { Location, Flag, Capital, Nature(Group) }              // Topic::ALL → Topic::COUNTRIES: [Self; 3]
impl Topic { pub fn group(self) -> Option<Group> }                     // None for the three country topics

pub struct Setup { /* as now */ pub famous: bool }                     // Famous, not All
impl Catalog {
    pub fn things(&self, setup: &Setup) -> Vec<Thing>;                 // was places()
    pub fn questions(&self, setup: &Setup) -> Vec<(Thing, Topic)>;
}
pub enum Prompt { Name(String), Flag(Vec<u8>), Capital(String), Feature { kind: Kind, name: String } }
pub struct Question { pub prompt: Prompt, pub thing: Thing, pub answers: Vec<Thing>, pub topic: Topic }
pub enum Verdict { Ignored, Found(Thing), Won, Lost { clicked: Thing, answer: Thing } }
impl Game { pub fn mark(&self, thing: Thing) -> Mark }

pub struct Click { pub on: Option<Thing>, pub reach: Vec<Thing> }
/// A click while features are asked. `among` limits it to those of the group that take part.
pub fn click_feature(w: &World, p: Pt, scale: f32, among: impl Fn(FeatureId) -> bool) -> Click;
```

`click_feature`: markers and lines within `REACH_PX`; areas under the point, or within `REACH_PX` if the
feature is under `SMALL_PX`. `on` is the nearest marker or line, else the smallest area under the point, else
the nearest small area. `SpatialIndex::click` stays for places and returns `Thing::Place`. The caller picks
one by `question.topic.group()`, so a click never holds things of another group.

`answers` for a feature: all things in the game of the same group with the same name, and everything that is
part of one of them, through chains. `Location` answers stay among places.

Keys: nature adds the group ids to the joined topics. If a group is asked, `:all-ranks` follows the
continents when `famous` is false **and** that changes the questions. The country list is left out if no
country topic is asked. The order after that stays: list, limit, `no-gray`.

- [ ] **Step 1: Write failing tests** in `game.rs`, `setup.rs` and `thing.rs`:
  - `a_part_is_right_for_the_whole_but_not_the_reverse`, also through a chain of three.
  - `a_country_is_ignored_while_a_river_is_asked`: `Click::default()` from `click_feature` over land gives `Ignored`.
  - `namesakes_are_both_right_and_the_asked_one_turns_gray`.
  - `the_smallest_of_overlapping_areas_was_clicked`, and the larger one is right when asked.
  - `rivers_and_markers_are_reached_from_14_pixels`: 13.9 hits, 14.1 does not.
  - `mixed_games_ask_both`: Location and Lakes in one pile, no thing twice in a row where avoidable.
  - `unnamed_lakes_take_no_part`.
  - `keys_of_nature_games`: `"lakes:north-america"` when famous; `"lakes:north-america:all-ranks"`; the
    country list changes nothing for lakes alone; `"find-places+lakes:africa:iso-3166"`. Every expectation in
    `keys_tell_games_apart` stays unedited except for the new field.
- [ ] **Step 2: Real data**, in `tests/setup.rs`: extend `the_menu_counts_what_the_game_asks` to each group,
  famous or not; with all seven continents the counts are those of the design; every asked feature is reached
  by a click on its `label_at` or on a vertex of its line or outline, at scale 4000.
- [ ] **Step 3:** Implement. Fix the uses in `atlas-app` so that it compiles and plays country games as before.
- [ ] **Step 4:** `cargo test --workspace --all-features` passes. Commit "Let a game ask about natural places".

### Task 4: The map in a nature game

**Files:** Modify `crates/atlas-app/src/map/{mod,gl,render,features,input,colors}.rs`, `window/game.rs`.

**Interfaces — Produces:**

```rust
pub struct Look {
    pub marks: Vec<Mark>,              // by place number
    pub features: Vec<Mark>,           // by feature number
    /// The group being asked, or nothing for countries.
    pub group: Option<Group>,
    /// Whether countries are asked at all. If not, they are pale.
    pub countries: bool,
    pub playing: bool,
}
impl Look { pub fn shows(&self, id: FeatureId, f: &Feature) -> bool; pub fn mark(&self, thing: Thing) -> Mark }
```

- `shows`: features that take part. Lakes and rivers always; the other groups only while asked. The wrong and
  the right one of a lost game always.
- Zoom does not hide anything that takes part. Peaks and famous places are the markers of the explorer,
  without names and without dropping markers that overlap.
- Seas, bays, straits, ranges and deserts are drawn as a faint fill with an outline, from a new mesh
  `Level::outlines` with one item per feature that has one. It is built only if a game needs it, so that the
  explorer keeps its memory: `Level::build(world, lod, now, with_outlines: bool)`.
- Marks: `Found` gray, `Right` flashes, `Wrong` red, `Answer` accent outline, all as for places. The aimed
  thing gets the accent outline; a line gets a wider accent line and a marker an accent ring.
- `aimed` becomes `Cell<Option<Thing>>`.
- After a loss the two features are named, like places now, through `name_ending`.

- [ ] **Step 1: Write failing tests:** `Look::shows` for each rule above; an item of `Level::outlines` for
  each fixture feature with an outline, and none without `with_outlines`; `found_places_are_grey_and_stand_out`
  also against `theme.river` and `theme.ocean`, as lakes and seas turn gray.
- [ ] **Step 2:** Implement; `cargo test -p atlas-app` passes.
- [ ] **Step 3:** `cargo test -p atlas-app -- --ignored` passes in a headless Sway session.
  Commit "Draw natural places in a game".

### Task 5: Menu, question and records

**Files:** Modify `crates/atlas-app/src/{game_menu,game_ui,settings}.rs`, `window/game.rs`, the schema, `po/`, `README.md`, the metainfo file.

- Between "Countries" and "Where": heading "Nature", nine toggle buttons with the names of the design (Seas,
  Bays, Straits, Lakes, Rivers, Peaks, Ranges, Deserts, Famous Places), and a row "Which Ones" with Famous
  and All, visible only if a group is ticked. "Count as Countries" is visible only if a country topic is ticked.
- Settings: `game-topics` takes the group ids; new key `game-famous`, type `b`, default `true`.
- The bar shows "Find the river: Danube". One translatable text per kind, all 16, as a word put into a
  sentence cannot be translated well.
- After a loss the map flies to the feature's `bbox` with surroundings. The starting view is that of the
  chosen continents, as now, also without countries.

- [ ] **Step 1: Write failing tests:** a game with nature and `famous: false` survives saving; the first game
  is still Location alone; the summary line for lakes in North America equals `catalog.total`; the prompt text
  for each `Kind` is not empty and contains the name.
- [ ] **Step 2:** Implement; run `po/update.sh`; `cargo test --workspace --all-features` passes.
- [ ] **Step 3: Play it** in the running app and take a picture of each: one game per group; a mix of rivers
  and capitals; a win, a loss and a quit; graying out off; light and dark; a narrow window; Mercator. The
  explorer looks as before afterwards, with its layers as they were.
- [ ] **Step 4:** `ecumene --bench-pan` with all groups in play: p95 at most 17.4 ms. Add the numbers to
  `docs/performance.md`.
- [ ] **Step 5:** Commit "Offer games about natural places".
