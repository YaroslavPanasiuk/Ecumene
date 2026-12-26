# Historical Maps Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show the world of ten earlier years, chosen in the Advanced window, with a description of every state.

**Architecture:** `atlas-build` turns Cliopatria and `data/history.toml` into `assets/history.ecu`, with one
section per year. The app turns the chosen year into an ordinary `World` whose places are the old states, so
search, hit testing, labels, projections and a later game work unchanged. Today's places become its land: states
reach a little past the coast in the file and are cut at today's land when drawn and hit.

**Tech Stack:** Rust, GTK 4, libadwaita 1.6, OpenGL through glow. `atlas-build` gains `zip` (deflate only).

**Spec:** `docs/superpowers/specs/2026-12-26-historical-maps-design.md`

## Global Constraints

- Years: 1250 BC, 500 BC, 323 BC, AD 117, 800, 1279, 1492, 1815, 1914, 1938.
- `world.ecu`, its format and the monthly job do not change. New fields of `World` and `Place` are `#[serde(skip)]`.
- `history.ecu` is installed next to `world.ecu`, is under 5 MB, and is not read while today's map is shown.
- An old map appears within a second and pans at 60 frames per second.
- `atlas-core` stays free of GTK. All interface text goes through `tr` or `trf`.
- Descriptions are the first two sentences of the English Wikipedia article, CC BY-SA 4.0. Borders are
  Cliopatria, CC BY 4.0. Both are credited, saying that the data was changed.
- Every task ends with these passing, each through `nix develop -c`: `cargo fmt --check`,
  `cargo clippy --workspace --all-features --all-targets -- -D warnings`, `cargo test --workspace --all-features`.
- Work on the branch `historical-maps`. End commit messages with the session's attribution line.

## Review Focus

- `history.ecu` is missing or damaged while an old year is remembered: today's map appears (Tasks 1, 5).
- New monthly data arrives while an old map is shown: the old map stays, on the new land (Task 5).
- Play is pressed on an old map, then the continent window is cancelled: the old map is untouched (Task 6).
- The year is changed twice quickly, or together with the projection: only the last choice is shown (Task 5).
- The pointer rests on a state when the map changes to one where that land is empty: its card goes (Task 5).

## Files

| File | Responsibility |
|---|---|
| `atlas-core/src/history.rs` (new) | years, states, the file, turning a year into a `World` |
| `atlas-core/src/{model,reproject,spatial}.rs` | what an old world adds; projecting it; hits only on land |
| `atlas-build/src/history.rs` (new) | states from Cliopatria and the list |
| `atlas-build/src/descriptions.rs` (new) | fetching descriptions from Wikipedia |
| `data/history.toml`, `data/descriptions.toml` (new) | corrections by hand; fetched texts |
| `atlas-app/src/{store,settings,layers,advanced}.rs` | loading and choosing a map |
| `atlas-app/src/map/{gl,mod}.rs` | drawing old states on today's land |
| `atlas-app/src/{hover,pane,search_ui,about,window}.rs`, `window/game.rs` | texts, year badge, games |

---

### Task 1: Old worlds in the core

**Files:** create `crates/atlas-core/src/history.rs`; modify `lib.rs`, `model.rs`, `reproject.rs`, `spatial.rs`,
`fixtures.rs`, and every place that builds a `World` or `Place`.

**Produces:**

```rust
// history.rs. Years BC are negative; there is no year 0.
pub const YEARS: [i32; 10] = [-1250, -500, -323, 117, 800, 1279, 1492, 1815, 1914, 1938];
pub struct State { pub name: String, pub qid: String, pub article: String, pub from: i32,
                   pub to: Option<i32>,            // None: still exists
                   pub ruler: Option<PlaceId>,     // position among the states of the year
                   pub description: String, pub neighbours: Vec<PlaceId>, pub shape: Shape, pub color: u8 }
pub struct Era { pub year: i32, pub states: Vec<State> }
pub fn encode(eras: &[Era]) -> Vec<u8>;
pub fn decode(bytes: &[u8], year: i32) -> Result<Era, FormatError>;   // unpacks only that year
impl Era { pub fn validate(&self) -> Result<(), String>;
           pub fn into_world(self, today: World) -> World; }          // both in Equal Earth
// model.rs
pub struct Past { pub from: i32, pub to: Option<i32>, pub article: String, pub description: String }
// Place gains `#[serde(skip)] pub past: Option<Past>`
pub struct Old { pub year: i32, pub land: Vec<Shape> }                // land: the shapes of today's places
// World gains `#[serde(skip)] pub old: Option<Old>`
```

File: magic `ECUHIST\0`, version `1u32`, then a section listing the years, then one section per year, packed as
in `format.rs`, whose section functions become `pub(crate)`.

`into_world` keeps `data_version`, `built`, `credits` and `features` of today, and has no disputes or conflicts.
A state becomes a `Place` with `key` = name, `sovereign` = ruler, empty `facts`, `status: Special`, `past` set.

- [ ] **Step 1: Tests.** `fixtures::tiny_era()`: year 1914, "Oldland" over part of Bigland and beyond its coast,
  "Oldland Colony" ruled by it.
  - `round_trip`; `a_year_that_is_not_in_the_file_is_corrupt`; `other_years_may_be_damaged`: bytes of one year
    overwritten, the other still decodes; `truncated_is_corrupt_not_panic` over every length.
  - `validate` refuses a ruler or neighbour out of range, a state that rules itself, an unsound shape, colour ≥ 6.
  - `into_world`: the world validates, has 2 places, `old.land.len()` equals today's places, features stay.
  - `spatial`: `old_states_are_hit_only_on_land`: a point of Oldland on Bigland hits it; one past the coast,
    and Bigland's land without a state, give `None`.
  - `reproject`: `old.land` moves with everything else.
- [ ] **Step 2:** Run `cargo test -p atlas-core --all-features`; the new tests fail.
- [ ] **Step 3:** Implement. `SpatialIndex` gets a second tree with the parts of `old.land`, asked first in `hit`
  and `click` when `world.old` is set. Dots stay reachable without land under them.
- [ ] **Step 4:** All checks pass. Commit "Hold worlds of earlier years".

### Task 2: Build states from the source

**Files:** create `crates/atlas-build/src/history.rs`, `data/history.toml`; modify `main.rs`, `Cargo.toml`,
`data/sources.toml`, `topology.rs` (neighbours only, if needed).

**Consumes:** Task 1's types; `topology::build_shapes`; `world::drafts()` for today's places.
**Produces:** `pub fn eras(source: &[u8], list: List, land: &[(String, MultiPolygon<f64>)], texts: &Texts) -> Result<Vec<Era>>`
and the command `atlas-build history --out <file>`. Until Task 3, `Texts` is an empty map.

Source, `[history]` in `sources.toml`:
`https://raw.githubusercontent.com/Seshat-Global-History-Databank/cliopatria/04b4e06bb4cce4f4834a057efbd23d4453619256/cliopatria.geojson.zip`,
sha256 `20d8e38baf8ea958d149883bc9b8e10f72c703bfdc79cb655b4fe16534c2f003`. It is v0.2.2. Leave `__MACOSX` out.

Rules, in order:
1. A record is in a year if `FromYear <= year <= ToYear`. Names in brackets and type `RELATION` are left out.
   Records with one name in one year are one state.
2. Dates run from the lowest `FromYear` to the highest `ToYear` of all records with the name; 2024 becomes `None`.
3. `MemberOf` is split at `;`. A group found in `[rulers]` gives its ruler, unless that is the state itself or
   absent in that year. Other groups mean nothing.
4. Corrections from the list apply. One that matches nothing, or names an absent ruler, is an error.
5. Reach past the coast, with `REACH = 0.3` degrees: `inland` is today's land shrunk by `REACH`. From the largest
   state to the smallest, add `buffer(state, REACH) − inland − all other states`.
6. In 1914 and 1938, an island of today under 5,000 km² that no state touches goes to the nearest state within 1°.
7. `build_shapes` per year. Colours: a state always has the colour of its topmost ruler. Such families are
   coloured as one, trying up to 1,000 orders from a fixed seed and keeping the one with the fewest neighbours of
   different families in one colour.

`data/history.toml`, unknown fields refused:

```toml
[rulers]
"(British Empire)" = "United Kingdom"
"(French Third Republic)" = "French Third Republic"
"(Netherlands)" = "Netherlands"
"(Portuguese Empire)" = "Kingdom of Portugal"
"(Spanish Empire)" = "Kingdom of Spain"

[[change]]                 # Applies to `years`, or to all years that have the name.
name = "Belgian Congo"
ruler = "Kingdom of Belgium"   # also: rename, article, qid, from, to, drop, years

[[add]]
name = "Mexico"
years = [1914]
article = "Mexico"
qid = "Q96"
from = 1821
like = { name = "Mexico", year = 1920 }   # or: places = ["NZL"], keys of today's places

[gaps]                     # Today's places that rightly have no state.
1914 = ["ATA"]
1938 = ["ATA"]
```

- [ ] **Step 1: Tests** on small hand-written GeoJSON, one per rule: `groups_and_relations_are_left_out`,
  `dates_span_all_records`, `members_of_a_ruling_group_have_a_ruler`, `other_groups_do_not_rule`,
  `a_correction_must_match`, `a_state_reaches_past_the_coast_but_not_inland`, `states_do_not_overlap`,
  `only_modern_years_fill_islands`, `families_share_a_colour_and_neighbours_do_not`.
- [ ] **Step 2:** Run `cargo test -p atlas-build history`; they fail.
- [ ] **Step 3:** Implement; the ten years may be built with `http::parallel`'s pattern on four threads.
- [ ] **Step 4: Fill the list.** `history` prints, per year: states, rulers, clashing colours, and for 1914 and
  1938 each of today's places whose `label_at` is in no state and not in `[gaps]`, which is also an error. Work
  through it until it is clean. At least: Mexico 1914; New Zealand 1914 and 1938; rulers of the German, Italian,
  Belgian, Portuguese, Danish, Japanese and American dependencies; "British Africa" (article "British Empire").
  For earlier years, look at the lists of states and correct plain mistakes only.
- [ ] **Step 5: Test on real data**, `#[ignore = "needs the downloaded files"]`: `the_real_list_fits_the_real_file`:
  ten eras validate; these points hit: AD 117 (12.5, 41.9) "Roman Empire"; 1914 (14.4, 50.1) "Austria-Hungary";
  1914 (−99.1, 19.4) "Mexico"; 1938 (174.8, −41.3) New Zealand; 1914 (−100, −80) nothing.
- [ ] **Step 6:** All checks and the ignored test pass. Commit "Build states of earlier years".

### Task 3: Descriptions, and the finished file

**Files:** create `crates/atlas-build/src/descriptions.rs`, `data/descriptions.toml`, `assets/history.ecu`;
modify `main.rs`, `history.rs`.

**Produces:** `pub type Texts = BTreeMap<String, Text>` by article;
`pub struct Text { pub text: String, pub revision: u64, pub edited: bool }`; the command
`atlas-build descriptions`, which adds missing articles, keeps all others, and saves after every request.

- Request: `https://en.wikipedia.org/w/api.php` with `action=query&prop=extracts|revisions&exintro=1&explaintext=1
  &exsentences=2&rvprop=ids&redirects=1&format=json`, at most 20 titles each, one at a time, 5 seconds apart,
  through `http::send`, which obeys `Retry-After`. If refused after that, it stops, keeps what it has, and can be
  run again later. Do not work around the limit.
- A text is trimmed of empty brackets, double spaces and line breaks. `edited = true` marks one changed by hand.

- [ ] **Step 1: Tests:** `redirects_lead_back_to_the_asked_title`, `a_missing_article_is_named_in_the_error`,
  `empty_brackets_go`, `edited_texts_are_kept`, and in `history.rs` `a_state_without_a_text_is_an_error`.
- [ ] **Step 2:** They fail. **Step 3:** Implement; they pass.
- [ ] **Step 4:** Run `descriptions`, then read every text. Fix those cut mid-sentence (often after "c." or "r."),
  about something else, or under 40 characters. List the changed ones for the owner.
- [ ] **Step 5:** Run `history --out assets/history.ecu`. Add the test `the_file_is_complete` in
  `crates/atlas-core/tests/history_data.rs`: all of `YEARS` decode; every state has a name, an article, a
  description, and `from <= year <= to`; the file is under 5 MB.
- [ ] **Step 6:** All checks pass. Commit "Describe the states of earlier years".

### Task 4: Draw an old map

**Files:** modify `crates/atlas-app/src/map/{gl,mod,colors}.rs`, `layers.rs`, the settings schema.

**Consumes:** `World::old`. **Produces:** setting `show-todays-borders` (`b`, default false);
`Layers::todays_borders: bool`; `Level` gains `land: Mesh`, empty for today's world; `Frame` gains
`land: Option<RGBA>` (set for old maps) and `todays_borders: Option<RGBA>`; `Theme::empty_land(&self) -> Rgb`,
a neutral that is neither the sea nor any fill, in light and dark.

Order when `land` is set: fill land in the neutral colour and mark it in the stencil; states' fill, borders and
the selected outline only where marked; waters; today's borders at 35 % of the border colour, 0.8 px, if on; coast
last, by outlining land outside the marked area. Without `show-borders`, land and states all have one colour.

- [ ] **Step 1: Tests:** `an_old_world_has_land_and_todays_has_none` for `Level::build`;
  `empty_land_differs_from_sea_and_fills` in both themes; the settings test of `layers.rs` covers the new key.
- [ ] **Step 2:** They fail. **Step 3:** Implement. **Step 4:** All checks pass, also
  `cargo test -p atlas-app -- --ignored`. Commit "Draw old states on today's land".

### Task 5: Choose a map

**Files:** modify `store.rs`, `settings.rs`, `advanced.rs`, `window.rs`, `style.css`, the schema, `flake.nix`
(install `assets/history.ecu`; check it in `installCheckPhase`).

**Produces:** setting `history-year` (`i`, default 0 = today; unknown years count as today);
`settings::year(&gio::Settings) -> Option<i32>`; `store::load(projection, year: Option<i32>) -> Result<Atlas>`;
`store::has_history() -> bool`, true if the file exists; `hover::year(i32) -> String`: "1250 BC", "AD 117", "1914".
AD is written before years under 1000 only.

- Window: group "History" at the top. `adw::ComboRow` "Map": Today, then `YEARS`. `SwitchRow` "Today's Borders",
  subtitle "Faint lines over an old map", sensitive only on an old map. The group is insensitive without the file.
- Badge: a label with the year at the top centre of the map, class `osd`, not a target for the pointer, hidden
  for today and in games.
- `history-year` changes run `load()`, whose counter already lets only the latest win. `shown` compares data
  version and year: both equal means `show_projected`, otherwise `show`; a selection is kept only for one year.
- If an old map cannot be read, `load` warns, shows today's and says "This map could not be opened" in a toast.
- `finish_check` with new data on an old map calls `load()` instead of showing the new world directly.
- The legend for disputes and conflicts is hidden on old maps.

- [ ] **Step 1: Tests:** `years_are_written_as_people_do`; `an_unknown_year_is_today`;
  `an_old_atlas_keeps_the_version_of_its_land`; `a_damaged_history_file_is_an_error_and_not_a_panic`, on a
  function `old_world(bytes: &[u8], year: i32, today: World) -> Result<World>`.
- [ ] **Step 2:** They fail. **Step 3:** Implement.
- [ ] **Step 4:** All checks pass. In the app: every year in light and dark; a quick change of year and projection;
  a restart; the file renamed away; the pointer resting on land that becomes empty.
  Commit "Choose a map of an earlier year".

### Task 6: Tell about states, and play

**Files:** modify `hover.rs`, `hover_card.rs`, `pane.rs`, `search_ui.rs`, `about.rs`, `window/game.rs`, `README.md`,
the first design's non-goal, `po/ecumene.pot` through `po/update.sh`.

- Hover, for a place with `past`: name; dates as "27 BC – AD 395", "1821 – today".
- Pane: title; dates; the description as note; rows "Ruled by" and, before 1815, "Borders" = "Estimated";
  links "Rules over" and "Neighbours"; source "Wikipedia" at `https://en.wikipedia.org/wiki/<article>`, with
  spaces as `_` and the rest percent-encoded. No row of today's facts.
- Search results show the dates where today's show the status.
- About and README credit "Borders of earlier years: adapted from Cliopatria, CC BY 4.0" and "Descriptions of
  states: adapted from Wikipedia, CC BY-SA 4.0". README lists the feature and the two commands.
- Game: on an old map, Play loads today's `Atlas` in the background and passes it to the continent window. Only
  starting the game shows it; cancelling changes nothing. `Round::before` keeps the camera, and no selection from
  an old map. Leaving the game calls `load()` if the year in the settings is not the one shown.

- [ ] **Step 1: Tests:** `a_state_says_when_it_was`; `a_state_has_a_description_ruler_and_source`;
  `early_borders_are_called_estimates` (800 yes, 1815 no); `an_article_address_is_encoded` ("Kingdom of Hawaiʻi");
  `no_facts_of_today_on_old_maps`.
- [ ] **Step 2:** They fail. **Step 3:** Implement.
- [ ] **Step 4:** All checks pass. In the app: search a state, follow its ruler, play and leave from an old map,
  cancel the continent window.
- [ ] **Step 5: Measure** with `--bench-pan` on 1914 and 1938, and the time to change a map, in a release build:
  60 frames per second and under a second. Add the numbers to `docs/performance.md`.
- [ ] **Step 6:** Commit "Tell about states of earlier years". The owner then looks at all ten maps.
