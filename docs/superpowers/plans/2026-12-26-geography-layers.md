# Geography Layers Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show seas, lakes, rivers, mountains and famous natural places on the map, chosen in an "Advanced…" window.

**Architecture:** `atlas-core` gains `Feature`, stored in a fourth section of the world file. `atlas-build` makes
features from pinned Natural Earth layers and `data/geography.toml`. The app draws lakes and rivers with OpenGL,
names and markers with the scene graph, and keeps what is shown in one `Layers` value read from the settings.

**Tech Stack:** Rust, GTK 4, libadwaita 1.6, OpenGL through glow. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-26-geography-layers-design.md`

## Global Constraints

- `FORMAT_VERSION` stays 1; the first three sections keep their exact bytes.
- `atlas-core` has no GTK. The monthly job asks no new service.
- All interface text goes through `tr` or `trf`.
- Data file under 15 MB; 60 frames per second with every layer on; at most 25 MB more memory.
- Every task ends with these passing, each through `nix develop -c`: `cargo fmt --check`,
  `cargo clippy --workspace --all-features --all-targets -- -D warnings`,
  `cargo test --workspace --all-features`.
- Work on the branch `geography-layers`. End commit messages with the session's attribution line.

## Review Focus

- Newer downloaded data without geography: the layers still work, from the bundled file (Task 1).
- A later data file with a kind this app does not know: countries still load (Task 1).
- Records in Natural Earth without a name or with empty geometry: lakes are drawn unnamed, others left out;
  no panic (Task 2).
- A lake or river found by search at world zoom, below its usual zoom: it is still drawn and named (Tasks 5, 6).
- Switching a layer off, or starting a game, with the pointer resting on a feature: its card goes (Task 7).

## Files

| File | Responsibility |
|---|---|
| `atlas-core/src/geography.rs` (new) | `Feature`, kinds, layers, when to show, what is under a point |
| `atlas-core/src/{format,reproject,model,search,spatial,fixtures}.rs` | storing, projecting, finding |
| `atlas-build/src/geography.rs` (new) | features from Natural Earth and the list |
| `data/geography.toml` (new), `data/sources.toml` | the hand-kept list; pinned layers |
| `atlas-app/src/layers.rs` (new) | which layers are on, from and to the settings |
| `atlas-app/src/advanced.rs` (new) | the window with the switches |
| `atlas-app/src/map/features.rs` (new) | names and markers of features |
| `atlas-app/src/map/{mesh,gl,render,mod,input,colors}.rs` | lakes, rivers, hover |
| `atlas-app/src/{hover,hover_card,search_ui,window,legend,updater}.rs` | card, search, wiring, fallback |

---

### Task 1: Features in the world file

**Files:** create `crates/atlas-core/src/geography.rs`; modify `lib.rs`, `model.rs`, `format.rs`, `reproject.rs`,
`fixtures.rs` in the same crate, `crates/atlas-app/src/updater.rs`, and every place that builds a `World`.

**Produces:**

```rust
pub enum Layer { Seas, Lakes, Rivers, Mountains, FamousPlaces }          // Copy, Eq, Hash
impl Layer { pub const ALL: [Self; 5]; }
pub enum Kind { Ocean, Sea, Gulf, Bay, Strait, Lake, Reservoir, River, Peak, Range,
                Desert, Canyon, Waterfall, Cape, Island, Sight }         // new kinds only at the end
impl Kind { pub fn layer(self) -> Layer; }
pub enum Fact { HeightM(i32), LengthKm(u32), AreaKm2(u32) }
pub enum Form { Name, Point, Area([Vec<Polygon>; 3]), Line([Vec<Vec<Pt>>; 3]) }  // coarsest first
pub struct FeatureId(pub u16);
pub struct Feature { pub key: String, pub name: String, pub aliases: Vec<String>, pub kind: Kind,
                     pub rank: u8, pub label_at: Pt, pub bbox: [f32; 4], pub fact: Option<Fact>, pub form: Form }
impl Feature { pub fn is_sound(&self) -> bool; }
// model.rs: World gains `pub features: Vec<Feature>`; FeatureId is the position in it.
```

An unnamed lake has an empty `name`. `World::validate` refuses unsound features: rank over 6, a number that is
not finite, a ring under 3 points, a line under 2.

- [ ] **Step 1: Tests.** `tiny_world()` gains four features: a named lake, an unnamed lake, a two-part river, a peak.
  - `format::round_trip` covers them.
  - `files_from_before_geography_can_be_read`: the file cut after its third section decodes with `features == []`.
  - `a_section_from_the_future_counts_as_missing`: fourth section replaced with a zstd section of `[0xff; 40]`:
    decodes, `features == []`, places equal.
  - `truncated_is_corrupt_not_panic` also skips the length that ends after the third section.
  - `files_that_do_not_fit_together_are_refused` is unchanged; unsound features instead decode to `features == []`.
  - `reproject`: in Mercator `label_at`, `bbox`, polygons and lines move; an open line of two points 90° apart
    gets 91 points and is not closed.
  - `updater`: a downloaded "2027-01-01" without features over a bundled "2026-12-01" with them gives version
    "2027-01-01" with the bundled features.
- [ ] **Step 2:** Run `cargo test -p atlas-core -p atlas-app`; the new tests fail.
- [ ] **Step 3:** Implement. A section that is too short is still `Corrupt`; only its contents may be unreadable.
  `encode` always writes the section. `load_best` fills empty `features` from the bundled file, before projection.
- [ ] **Step 4:** All checks pass. Commit "Keep geographical features in the world file".

### Task 2: Build the features

**Files:** create `crates/atlas-build/src/geography.rs`, `data/geography.toml`; modify `main.rs`, `world.rs`,
`data/sources.toml`.

**Consumes:** Task 1's types.
**Produces:** `pub fn build() -> Result<Vec<Feature>>` in Equal Earth, called by `world::build`; command
`atlas-build geography --into <file>`, which replaces only the features of an existing file.

Sources, all `https://raw.githubusercontent.com/nvkelso/natural-earth-vector/v5.1.2/geojson/ne_10m_<name>.geojson`:

| Name | sha256 |
|---|---|
| `geography_marine_polys` | `53f865e8ffa966cdd402145c82c5cd14ee7ce974cd0eb9a3f59f03a4cfd2d66c` |
| `lakes` | `2d036f53dedec578001c5c30c2959ee7d4eebc1306900fa4367c49929ec8f2d9` |
| `rivers_lake_centerlines` | `bb854a900ecbd3b408df46d5e16e3e0f974ba55993f9d8b5c26e855273c0905a` |
| `geography_regions_polys` | `b7b26e50ea917d3696aec87f932def2bf5f890f5770e441d59c162c6f4c92a77` |
| `geography_regions_elevation_points` | `f98a16867867146ec4146d6d4b18c823eeedb2825947de666116cf9a4e3f43cb` |

Property names differ in case between files, so compare them in lower case.

Rules:
- Rank is `scalerank`; over 6 is left out unless the list gives a rank.
- Names come from `name_en`, then `name`. Lakes use `name` first, as their `name_en` is "Erie". The other one
  becomes an alias. Names all in capitals become title case.
- Marine: `ocean`, `sea`, `gulf`, `bay`, `strait`; `channel` and `sound` are straits; the rest are left out.
- Regions: `Range/mtn` is `Range`, `Desert` is `Desert`; other classes only if the list names them.
- Peaks: class `mountain` only. `elevation` is the height.
- Rivers: `River` and `Lake Centerline` together. Parts with the same `name_en` whose boxes are under 1° apart
  are one river, so the Danube is one and the two Colorados stay two. Its rank is the lowest of its parts.
- Label: polygons use the interior point of the largest part, rivers the middle of the longest part by length.
- Simplify in projected space with `TOLERANCE` from `topology.rs`; lakes may use `build_shapes`. A lake too
  small for a level is absent there.

`data/geography.toml`, unknown fields refused:

```toml
[[change]]            # A name must match exactly `count` features, 1 unless given, or the build stops.
name = "Amazonas"     # After the naming rules above.
kind = "river"
rename = "Amazon"     # Optional: rename, rank, drop, height_m, length_km, area_km2, aliases, as.
rank = 0
length_km = 6400

[[place]]             # A feature that Natural Earth lacks, drawn as a point.
name = "Angel Falls"
kind = "waterfall"
at = [-62.5356, 5.9675]
rank = 2
height_m = 979
```

Contents of the list. Look values and positions up in Wikidata once (P625, P2043, P2044, P2046, P2048), and
check each item's label and description before copying:
- **Rivers, with lengths:** Amazon, Nile, Yangtze, Mississippi, Missouri, Yenisei, Yellow River, Ob, Irtysh, Paraná,
  Congo, Amur, Lena, Mekong, Mackenzie, Niger, Brahmaputra, Murray, Volga, Indus, Ganges, Danube, Euphrates, Tigris,
  Zambezi, Yukon, Rio Grande, Colorado (of the west), Orinoco, Dnieper, Don, Dniester, Rhine, Elbe, Vistula, Loire,
  Seine, Rhône, Po, Tagus, Thames. Ranks 0 to 3, the smaller European ones 4.
- **Lakes, with areas:** every named lake of rank 0 or 1.
- **Peaks to raise to rank 1 to 3:** Matterhorn, Mount Fuji (drop "Fuji Station (Japan)"), Mount Olympus (2917 m,
  Greece), Vesuvius, Etna, Ben Nevis, Hoverla, Triglav, Mount Rainier, Aoraki / Mount Cook, Mauna Kea, Popocatépetl,
  Pico de Orizaba, Mount Ararat, Damavand, Mount Logan, Teide, Fitz Roy, Mount Erebus, Krakatoa, Tambora.
  **To add:** Cotopaxi, Annapurna, Mount St. Helens, Table Mountain. **To drop:** Cerro La Raya.
- **Famous places:** Grand Canyon, Yarlung Tsangpo Grand Canyon, Colca Canyon, Fish River Canyon, Verdon Gorge;
  Niagara, Iguazu, Victoria and Angel Falls, Gullfoss, Rhine Falls; Cape of Good Hope, Cape Agulhas, Cape Horn,
  North Cape, Cape Verde, Cape Comorin, Point Barrow, Cape Finisterre; Galápagos, Easter Island, Madagascar,
  Socotra, Bali, Sicily, Crete, Svalbard, Bora Bora, Zanzibar (kind `island`); Great Barrier Reef, Uluru,
  Ha Long Bay, Yellowstone, Yosemite Valley, Monument Valley, Giant's Causeway, Cliffs of Moher, Plitvice Lakes,
  Pamukkale, Cappadocia, Zhangjiajie, Serengeti, Ngorongoro, Okavango Delta, Danube Delta, Pantanal, Salar de Uyuni,
  Richat Structure, White Cliffs of Dover, Geirangerfjord, Milford Sound, Dead Sea shore, Death Valley,
  Bialowieza Forest (kind `sight`).

- [ ] **Step 1: Tests** on small inline GeoJSON: each class goes to its kind and layer; "Erie" is named "Lake Erie";
  "INDIAN OCEAN" becomes "Indian Ocean"; two "Danube" parts join and two far "Colorado"s do not; an unnamed lake
  stays with an empty name, an unnamed peak goes; `"coordinates": []` is skipped; a change that matches 0 or 2
  features is an error naming it; a dropped feature is gone; a place 200° east is an error.
- [ ] **Step 2:** They fail; implement; they pass.
- [ ] **Step 3:** Fill in the list. An `#[ignore]` test that needs the downloaded files builds everything and
  asserts that each layer has features and that no two features of one kind share both name and rounded position.
- [ ] **Step 4:** All checks pass. Commit "Build geographical features".

### Task 3: Bundled file

**Files:** `assets/world.ecu`, `crates/atlas-core/tests/world_data.rs`.

- [ ] **Step 1: Tests on the real file.** Present, with the right kind: Pacific, Atlantic (North and South), Black
  Sea, Lake Victoria, Lake Baikal, Amazon, Nile, Danube, Dnieper, Mount Everest, Mount Fuji, Hoverla, Alps, Sahara,
  Grand Canyon, Victoria Falls. Positions: the country under Everest is Nepal or China, under Hoverla Ukraine, under
  the Grand Canyon the United States, under Uluru Australia, under Fuji Japan. Everest is 8848 or 8849 m high.
  Every famous place is within 0.05 projected units of land. In all eight projections `validate()` is `Ok`.
- [ ] **Step 2:** They fail. Run `cargo run --release -p atlas-build -- geography --into assets/world.ecu`; they pass.
- [ ] **Step 3:** Confirm that the first three sections are byte-identical to `git show HEAD:assets/world.ecu`, and
  that the file is under 8 MB. If it is larger, leave out rivers and lakes of rank 6 and say so.
- [ ] **Step 4:** Commit "Add geography to the bundled data".

### Task 4: Settings and the Advanced window

**Files:** create `atlas-app/src/layers.rs`, `atlas-app/src/advanced.rs`; modify the schema, `window.rs`,
`window/game.rs`, `legend.rs`, `map/{mod,gl,render,input}.rs`, `atlas-core/src/spatial.rs` and its callers.

**Produces:**

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layers { pub names: bool, pub disputes: bool, pub conflicts: bool, pub geography: [bool; 5] } // Layer::ALL order
impl Layers { pub fn read(s: &gio::Settings) -> Self; pub fn has(&self, layer: Layer) -> bool; }
pub fn key(layer: Layer) -> &'static str;
pub fn turn_on(s: &gio::Settings, key: &str);
MapView::set_layers(&self, layers: Layers)          // replaces set_show_conflicts
advanced::present(parent: &impl IsA<gtk::Widget>, settings: &gio::Settings)
// spatial.rs: pub struct Areas { pub conflicts: bool, pub disputes: bool }
SpatialIndex::hit(&self, w: &World, p: Pt, slop: f32, areas: Areas) -> Option<Hit>
```

Keys: `show-country-names` and `show-disputes`, default true; the existing `show-conflicts`; `show-seas`,
`show-lakes`, `show-rivers`, `show-mountains`, `show-famous-places`, default false.

- [ ] **Step 1: Tests.** `spatial`: with `disputes: false` a point in Greyzone hits Bigland, and a dispute that is a
  dot is not hit. `layers`: every key is in the schema with the default above.
- [ ] **Step 2:** They fail; implement. The window is an `adw::PreferencesDialog` titled "Show on Map", with groups
  "Political" and "Geography" of `adw::SwitchRow`s bound with `settings.bind`, labels and subtitles as in the spec's
  sketch, and no search. The menu gets "_Advanced…" (`win.advanced`) in place of "Show _Conflict Areas"; the action
  is disabled during a game.
- [ ] **Step 3:** Names off hides all country names except the selected one's; the star and capital stay. Disputes
  off hides hatching, rings and the legend's entry, and works with conflicts on or off. An empty legend is hidden.
- [ ] **Step 4:** Run the app: each political switch acts at once behind the window and survives a restart; Escape
  closes the window; it fits at 360 × 300. All checks pass. Commit "Choose what the map shows in one window".

### Task 5: Lakes and rivers

**Files:** `atlas-app/src/map/{mesh,gl,mod,colors}.rs`, `atlas-core/src/geography.rs`.

**Produces:**

```rust
pub fn min_zoom(rank: u8) -> f32;   // [1.0, 1.5, 2.5, 4.5, 8.0, 14.0, 24.0][rank], relative to the whole world
MapView::spotlight(&self, feature: Option<FeatureId>)   // always drawn and named, until the next click
Mesh::lines(lines: impl Iterator<Item = (&[Vec<Pt>], [f32; 4])>) -> Mesh       // open, separated by BREAK
```

- [ ] **Step 1: Tests.** `min_zoom` is as above. `Mesh::lines`: two lines of 3 and 2 points give 7 outline points,
  each line ending in `BREAK`, none closed.
- [ ] **Step 2:** They fail; implement. Order: place fills, rivers, lakes, disputes, conflicts, borders, selection.
  Lakes use the sea's colour; rivers a new `Theme::river`, a stronger blue readable on every fill in light and dark.
  Rivers are 1.6 px wide for ranks 0 to 1, 1.2 px for 2 to 3, 0.9 px above. Unnamed lakes follow their rank.
  Nothing is drawn in a game. Meshes are built with each `Level` whether or not a layer is on, so switches are instant.
- [ ] **Step 3:** Look at it in light and dark: Lake Victoria with borders across it, the Nile through its lakes with
  Lakes on and off, red areas over water, Mercator. All checks pass. Commit "Draw lakes and rivers".

### Task 6: Names and markers

**Files:** create `atlas-app/src/map/features.rs`; modify `render.rs`, `labels.rs`.

**Produces:** `pub struct Drawn { pub names: Vec<(FeatureId, Rect)> }`, kept in `render::Cache` for hover.

- [ ] **Step 1: Tests.** A pure `candidates(world, layers, zoom, spotlight) -> Vec<FeatureId>`: respects layers and
  `min_zoom`; leaves out unnamed features; always includes the spotlight. Priorities: any country beats any feature,
  a lower rank beats a higher one, the spotlight beats everything.
- [ ] **Step 2:** They fail; implement. Countries and features go through one `place_labels` call. Area and line names
  are italic, in `Theme::river` for water and `Theme::text` at 0.75 for land. Peaks are a 9 px triangle and
  "Mount Everest" over "8,849 m"; famous points an 8 px diamond; both with the outline that the star has. A marker
  whose name does not fit is still drawn unless it overlaps another marker of lower rank. The spotlight's name is in
  the accent colour. Layouts are cached by feature.
- [ ] **Step 3:** Look at the world view, Europe and the Himalayas with every layer on: readable, countries first.
  `ecumene --bench-pan` with every layer on stays at 16.7 ms p95. All checks pass.
  Commit "Name geographical features".

### Task 7: Hover

**Files:** `atlas-core/src/geography.rs`, `atlas-app/src/{hover,hover_card}.rs`, `atlas-app/src/map/{mod,input}.rs`.

**Produces:**

```rust
FeatureIndex::new(w: &World) -> Self                     // in Atlas, next to SpatialIndex
FeatureIndex::hit(&self, w: &World, p: Pt, scale: f32, shown: impl Fn(FeatureId) -> bool) -> Option<FeatureId>
hover::feature_text(f: &Feature) -> CardText
MapView::hovered_feature(&self) -> Option<FeatureId>     // changes also emit "hovered"
```

- [ ] **Step 1: Tests.** `hit`: within 9 px of a point, else 5 px of a river, else on a lake; an unnamed lake or a
  feature not shown gives nothing. Cards: "Lake Victoria" with "Lake · 59,947 km²"; a peak "Peak · 8,849 m"; a river
  "River · 6,400 km"; without a fact just the kind.
- [ ] **Step 2:** They fail; implement. Names in `Drawn` are tried first. A feature's card replaces the country's and
  has no flag. Clicking is unchanged. Changing layers, starting a game or loading data looks under the pointer again.
- [ ] **Step 3:** Try the last line of Review Focus by hand. All checks pass. Commit "Tell about features on hover".

### Task 8: Search

**Files:** `atlas-core/src/search.rs`, `atlas-app/src/{search_ui,window}.rs`.

**Produces:** `Found::Feature(FeatureId)`; `Search::new(choose: impl Fn(Found) + 'static)`.

- [ ] **Step 1: Tests.** "everest" finds the peak; "dnipro" finds the Dnieper by its alias; a country comes before a
  feature of equal rank ("niger" gives the country, then the river); unnamed lakes are never found.
- [ ] **Step 2:** They fail; implement. A feature's row shows its kind where places show their status, and no flag.
  Choosing one closes the pane, turns on its layer, sets the spotlight and flies to its `bbox`, widened with
  `with_surroundings` from `window/game.rs`, which moves to `map/camera.rs`. Choosing a dispute turns on
  `show-disputes`. The placeholder stays "Search places".
- [ ] **Step 3:** Search "Danube" with all layers off, then in Mercator. All checks pass.
  Commit "Find geographical features by name".

### Task 9: Finish

- [ ] README: a line on the layers, `data/geography.toml` under "Map data", and rivers, lakes and names under
  Licences. Metainfo: one list item. About: "Shapes, borders and geography: Natural Earth, public domain."
- [ ] Run `po/update.sh`.
- [ ] Measure frame time, memory and first frame with every layer on; add a column to `docs/performance.md`. If memory
  grows by over 25 MB, build river and lake meshes only while their layer is on.
- [ ] Play one game with every layer on: no names, water or cards of features appear, and they return afterwards.
- [ ] All checks pass. Commit "Describe the geography layers".
