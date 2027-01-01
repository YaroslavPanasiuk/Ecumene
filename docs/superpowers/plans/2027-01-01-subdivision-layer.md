# A Layer of Subdivisions: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Explore shows the first-level subdivisions of countries that are large enough on the screen, with names, a
hover card and details.

**Architecture:** `atlas-core` learns to project units and to find one under a point. A new `map/units.rs` decides which
countries need their units, loads them on a worker thread and keeps a limited number. Units are a second answer beside
`Hit`, as natural features are, so that `Hit` and the code of games do not change.

**Tech Stack:** Rust, GTK 4.14, libadwaita 1.7, OpenGL through glow, GSettings, gettext.

**Spec:** `docs/superpowers/specs/2027-01-01-subdivision-layer-design.md`

## Global Constraints

- Nothing of `subdivisions.ecu` is read while the switch is off. Its bytes, units and meshes are freed when it goes off.
- `atlas-core` stays free of GTK. All interface text goes through `tr` or `trf`.
- Nothing newer than libadwaita 1.7 and GTK 4.14. Works at 360 × 300, in light and dark, by keyboard and screen reader.
- Learn, games and History never show units. `assets/subdivisions.ecu` and `data/` do not change.
- No CPU use while idle. Frame times stay within the target in `docs/performance.md`.
- Work on the branch `subdivision-layer`. Commit by path: the uncommitted test `diag_dialog_bg` in
  `crates/atlas-app/src/window/game.rs` belongs to the owner and is neither changed nor committed.
- Tests that open a window are `#[ignore = "needs a display"]` and run in a headless session with
  `GSETTINGS_BACKEND=memory`, never in the user's own session or settings.

Commands, all inside `nix develop`:

- **Unit:** `cargo test -p atlas-core -p atlas-app --all-features`
- **Window:** `GSETTINGS_BACKEND=memory cargo test -p atlas-app -- --ignored <name>` in a headless session
- **Lint:** `cargo fmt --check && cargo clippy --workspace --all-features --all-targets -- -D warnings`. Formatting that
  only concerns `diag_dialog_bg` is not ours to fix.

Every task ends with Unit, its Window tests and Lint passing, then a commit of one plain sentence with the attribution
line.

## Decisions

- **Measured on 2027-01-01:** reading the index takes 0.1 ms, the largest country (Russia) 3.3 ms, and all outlines at
  all levels are about 16 MB as points. So a worker thread and a cap are enough; nothing is split further.
- A country shows its units from `SHOWN_PX = 180.0`, its `SpatialIndex::size` times the camera's scale. Task 6 tunes it.
- `KEPT = 60` countries stay loaded. Those in view are never dropped; of the others the one seen longest ago goes first.
- Lines are 0.8 px wide in the border colour at 0.55 opacity, over waters and below disputes, conflicts and country
  borders.
- A selected unit keeps its outline while zoomed out, as a selected country does.

## Review Focus

- The file is missing or damaged: the map works, one warning is logged, and nothing retries on every frame (Task 2).
- The switch goes off, or the world is replaced, while a country is loading: its result is thrown away (Task 2).
- The projection changes while a unit is selected: it stays selected, in the right place (Task 5).
- The list of countries joins a territory to its ruler: a click there selects the country, not a wrong unit (Task 5).
- A unit on both sides of the date line, Chukotka: "fly to" frames its main part, not the whole world (Task 5).

---

### Task 1: Units in every projection and under a point

**Files:** Modify `crates/atlas-core/src/subdivisions.rs`, `crates/atlas-core/src/reproject.rs`,
`crates/atlas-build/src/subdivisions.rs` (test only). Test `crates/atlas-core/tests/subdivision_data.rs`.

**Interfaces — produces:**

```rust
impl Units {
    pub fn into_projection(self, to: Projection) -> Self; // in reproject.rs
    pub fn at(&self, p: Pt) -> Option<u16>;               // the unit whose finest outline holds the point
}
/// Places whose units are those from before a reform.
pub const OUTDATED: [&str; 2] = ["CAF", "COG"];
```

- [ ] **Step 1: Write the failing tests.**
  - `units_move_with_their_projection`: after `into_projection(Mercator)`, `shape.label_at` and `capital_at` of the
    fixture equal `Mercator.project` of their `locate`d originals within 1e-4; `EqualEarth` changes nothing.
  - `a_point_is_in_one_unit`: for two adjoining squares, `at([0.5, 0.5]) == Some(0)`, `at([1.5, 0.5]) == Some(1)`,
    `at([5.0, 5.0]) == None`, `at([f32::NAN, 0.0]) == None`.
  - In `subdivision_data.rs`, `places_are_found_in_every_projection`: the existing cities give the same key through
    `decode(..).into_projection(p).at(p.project(lon, lat))` for each of `Projection::ALL`.
  - In `atlas-build`, `the_bundled_file_has_what_the_list_says` also asserts that `still_old` is `Some` exactly for
    the keys in `OUTDATED`.
- [ ] **Step 2: Run Unit.** Expected: it does not compile.
- [ ] **Step 3: Implement.** Reuse `point` and `convert`. `at` tests `shape.bbox` before `Polygon::contains`.
- [ ] **Step 4: Run Unit and `cargo test -p atlas-build subdivisions`.** Expected: all pass.
- [ ] **Step 5: Commit** "Find subdivisions under a point in every projection".

### Task 2: The switch, and loading what is in view

**Files:** Create `crates/atlas-app/src/map/units.rs`. Modify `layers.rs`, `layers_ui.rs`, `store.rs`, `map/mod.rs`,
`about.rs`, `data/io.github.yaroslavpanasiuk.Ecumene.gschema.xml`, `flake.nix`.

**Interfaces — produces:**

```rust
// layers.rs
pub const SUBDIVISIONS: &str = "show-subdivisions";  // default false
pub struct Layers { /* … */ pub subdivisions: bool } // borders && the setting; false in learning()
// store.rs
pub fn subdivisions() -> Result<Vec<u8>>;            // the bundled file
// map/units.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UnitId { pub place: PlaceId, pub unit: u16 }
pub struct Country { pub units: Units, pub state: State, pub date: String }
#[derive(Default)] pub struct Loaded { /* bytes, countries by PlaceId, when each was last seen, what is on its way */ }
impl Loaded {
    pub fn get(&self, id: PlaceId) -> Option<&Arc<Country>>;
    pub fn wanted(&mut self, in_view: &[PlaceId]) -> Vec<PlaceId>; // neither loaded, on their way, nor known to fail
    pub fn insert(&mut self, id: PlaceId, country: Option<Arc<Country>>) -> Vec<PlaceId>; // returns those dropped
    pub fn clear(&mut self);
}
pub fn is_shown(size: f32, scale: f32) -> bool;      // size * scale >= SHOWN_PX
impl MapView {
    pub fn shows_units(&self) -> bool;               // layer on, no look, no progress, today's map
    pub(super) fn update_units(&self);               // starts loading what is missing
    pub fn country_units(&self, id: PlaceId) -> Option<Arc<Country>>; // only if loaded and shown at this zoom
}
```

- [ ] **Step 1: Write the failing tests.**
  - In `layers.rs`: the setting exists and is off by default; `learning()` has `subdivisions: false`; without borders
    `read` gives `false`. In `layers_ui.rs`: `Rows` gains `subdivisions: bool`, true only for today.
  - `loading_asks_once`: `wanted` returns an id the first time and not again while it is on its way, loaded, or after
    `insert(id, None)`.
  - `what_is_in_view_is_never_dropped`: with `KEPT + 5` countries in view none is dropped; once only one is in view,
    the next `insert` drops those seen longest ago until `KEPT` are left.
  - `a_country_shows_units_when_it_is_large`: `is_shown(0.1, 1800.0)`, `!is_shown(0.1, 1790.0)`.
  - Window tests: `units_load_only_with_the_switch` (off: `Loaded` has no bytes after zooming to Ukraine; on: 27 units
    arrive; off again: empty), `a_late_country_is_thrown_away` (off right after the start: still empty 500 ms later),
    `a_broken_file_is_read_once` (bytes `b"broken"`: no units, no panic, `wanted` stays empty).
- [ ] **Step 2: Run them.** Expected: they do not compile.
- [ ] **Step 3: Implement.** `update_units` is called from `set_camera`, `set_layers`, `set_atlas`, `set_look`,
  `set_progress` and `settle`. One `gio::spawn_blocking` task decodes all wanted countries and projects them. Its
  result counts only if `Arc::ptr_eq` holds for the atlas and the switch is still on, as in `prepare_outlines`. Places
  in the state `None` or `Within` are inserted as `None`.
- [ ] **Step 4: Add the row** "Subdivisions", subtitle "States, provinces and the like, once you zoom in", below "Country
  Names". Its `sensitive` is bound to `BORDERS`, as for disputes.
- [ ] **Step 5: Credit and package it.** About gets the line "Subdivisions: © OpenStreetMap contributors, Open Database
  License 1.0.", with a link to `https://www.openstreetmap.org/copyright`. `flake.nix` installs
  `assets/subdivisions.ecu`, and `installCheckPhase` runs `test -s` on it.
- [ ] **Step 6: Run** Unit, Window, Lint and `nix build`. Expected: all pass, and the file is in `result/share/ecumene`.
- [ ] **Step 7: Commit** "Load the subdivisions of countries in view".

### Task 3: Borders on the map

**Files:** Modify `crates/atlas-app/src/map/gl.rs`, `map/mesh.rs`, `map/units.rs`, `map/mod.rs`.

**Interfaces — produces:**

```rust
// gl.rs
pub struct UnitLines([Mesh; 3]);          // by level of detail
impl UnitLines {
    pub fn borders(units: &Units) -> Self; // only lines between two units: `Mesh::edges(..)[1]`
    pub fn around(unit: &Unit) -> Self;    // every ring, closed
}
impl Renderer {
    pub fn set_units(&mut self, id: PlaceId, lines: UnitLines) -> Result<()>;
    pub fn clear_units(&mut self, id: PlaceId);
    pub fn clear_all_units(&mut self);
    pub fn set_chosen_unit(&mut self, lines: Option<UnitLines>) -> Result<()>;
}
pub struct Frame<'a> { /* … */ pub units: &'a [PlaceId], pub unit_border: RGBA }
```

- [ ] **Step 1: Write the failing tests.** `only_lines_between_units_are_drawn`: two adjoining squares give one line of
  two points and no coast. `an_outline_is_closed`: `around` a square has five points before its `BREAK`.
- [ ] **Step 2: Run Unit.** Expected: it does not compile.
- [ ] **Step 3: Implement.** Lines are built in the worker task of Task 2. `draw` draws `f.units` after `waters` and
  before conflicts, with the values in Decisions, and the chosen unit like a selected place: accent, 2.6 px.
  `restart`, `destroy` and dropping a country free the buffers.
- [ ] **Step 4: Run** Unit, Window and Lint. Then take screenshots in the headless session of Europe at two zooms, in
  light and dark, and look at them. Expected: unit lines are clearly weaker than country borders, none follow a coast.
- [ ] **Step 5: Commit** "Draw the borders of subdivisions".

### Task 4: Names

**Files:** Modify `crates/atlas-app/src/map/render.rs`, `map/features.rs`.

**Interfaces — produces:** `pub fn unit_priority(width: f32) -> u32` in `features.rs`, at most
`UNITS - 1` with `const UNITS: u32 = 10_000`. `country_priority` and `priority` of features start at `UNITS` instead of 0, in
the same order as before; `Scene` gains `units: &[(PlaceId, Arc<Country>)]`.

- [ ] **Step 1: Write the failing tests.** `names_of_units_give_way`: `unit_priority(1e6)` is less than
  `priority(MAX_RANK, false)` and `country_priority(0.0)`, and `unit_priority(300.0) > unit_priority(200.0)`. The
  existing test of priorities still passes.
- [ ] **Step 2: Run Unit.** Expected: it does not compile.
- [ ] **Step 3: Implement.** A unit is named at `shape.label_at`, scale 0.8, in the text colour at 0.75 opacity, if its
  main part is at least 0.85 of the name's width, as for countries. Names show even if "Country Names" is off.
  Layouts are cached by `UnitId` and go with their country.
- [ ] **Step 4: Run** Unit and Window, and look at screenshots of Ukraine and Uganda. Expected: no overlaps, and the
  country is still named.
- [ ] **Step 5: Commit** "Name subdivisions where there is room".

### Task 5: Hovering, selecting and details

**Files:** Modify `map/input.rs`, `map/mod.rs`, `hover.rs`, `hover_card.rs`, `pane.rs`, `pane_view.rs`, `window.rs`.

**Interfaces — produces:**

```rust
// map: as for `Hit`. `hovered` and `activated` still have the country beneath.
pub fn hovered_unit(&self) -> Option<UnitId>;
pub fn activated_unit(&self) -> Option<UnitId>;
pub fn selected_unit(&self) -> Option<UnitId>;
pub fn select_unit(&self, unit: Option<UnitId>); // clears the selected `Hit`, and `select` clears the unit
// hover.rs
pub fn unit_text(country: &str, unit: &Unit) -> CardText;
// pane.rs
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target { Hit(Hit), Unit(UnitId) }      // the links of `PaneModel` lead to it
pub fn unit_rows(place: &Place, country: &Country, unit: u16) -> PaneModel;
```

- [ ] **Step 1: Write the failing tests.**
  - `unit_text`: title "Lviv oblast"; lines `["Oblast · Ukraine", "Lviv · 2.5 million"]`, the second with `population`
    as for places, and absent if neither fact is known.
  - `unit_rows`: subtitle "Oblast · Ukraine"; rows Local name, Capital, Population, Area, Data from, without the
    unknown ones; links "Country" and "Neighbours", sorted by name.
  - The note: none if `Checked`; "Not fully checked." if `Unchecked`; "Outdated: these are the subdivisions from before
    a reform." if the place is in `OUTDATED`.
  - Window tests, with real data: `a_click_selects_a_unit` (zoomed to Ukraine, Lviv gives UA-46; zoomed out, the
    country), `disputes_win_over_units` (Crimea with disputes on gives the dispute, off gives UA-43),
    `a_joined_territory_selects_its_country` (French Guiana with UN members gives France and no unit),
    `a_unit_stays_selected_in_another_projection`, `turning_it_off_closes_the_unit` (also with borders off and with
    History on), `flying_to_chukotka_frames_its_main_part` (the camera's zoom is above 3).
- [ ] **Step 2: Run them.** Expected: they do not compile.
- [ ] **Step 3: Implement.** A unit is looked for only where `hit_at` gives `Hit::Place(id)`, the place is no dot, and
  `country_units(id)` is there. A feature under the pointer still has the card. `select_unit` sets the accessible label
  to the unit's name. Following a unit flies to `shape.main_part()`; following "Country" selects the country.
  `show_projected` and a new world restore the unit by its key once its country has loaded.
- [ ] **Step 4: Run** Unit, Window and Lint. Expected: all pass.
- [ ] **Step 5: Commit** "Tell about a subdivision under the pointer or after a click".

### Task 6: Measure, tune and describe

**Files:** Modify `map/units.rs`, `docs/performance.md`, `README.md`, `po/ecumene.pot`.

- [ ] **Step 1: Measure** `--bench-pan` with a release build in one headless session, three times each with the layer off
  and on. Use `GSETTINGS_BACKEND=keyfile` with a temporary `XDG_CONFIG_HOME`. Expected: p50 and p95 within 0.5 ms of each
  other, and at most 30 MB more memory with it on. If not, stop and find out why.
- [ ] **Step 2: Look** at Europe, Africa, the Caribbean and Japan at several zooms, and at 360 × 300. Change `SHOWN_PX`
  if units crowd the map or come too late.
- [ ] **Step 3: Write** the table into `docs/performance.md` and the layer into the README; run `po/update.sh`.
- [ ] **Step 4: Run** the whole suite, `cargo test --workspace --all-features`, all Window tests and Lint.
- [ ] **Step 5: Commit** "Measure and describe the layer of subdivisions". Show the owner the screenshots and the numbers.
