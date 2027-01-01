# A Game About Subdivisions: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Custom Game can ask for the first-level subdivisions of one country, of continents or of the world.

**Architecture:** A game about subdivisions is played on a world of its own, as games on old maps are. Its places are
units, so marks, clicks and lessons work as they are. Beside them it has a second, small world of the chosen
countries, for coasts, country borders and countries that are too small on the screen to show units. A new topic,
`Subdivision`, and a country in `Setup` say what is played.

**Tech Stack:** Rust, GTK 4.14, libadwaita 1.7, OpenGL through glow, GSettings, gettext.

**Spec:** `docs/superpowers/specs/2027-01-01-subdivision-game-design.md`

## Global Constraints

- **First:** `2027-01-01-country-reminders.md` is finished and merged, and the owner's uncommitted changes are
  committed by them or with their consent. Both touch the same files. Then work on a branch `subdivision-game`.
- `assets/` and `data/` do not change. Nothing of `subdivisions.ecu` is read at start, unless a game about subdivisions
  is in Played Before and Learn is open.
- `atlas-core` stays free of GTK. Interface text goes through `tr` or `trf`, with a `Translators:` comment where the
  meaning is not plain.
- Nothing newer than libadwaita 1.7 and GTK 4.14. Works at 360 × 300, in light and dark, by keyboard and screen reader.
- Keys of existing scores, saved games and `practice.json` keep their meaning.
- Commit by path, with one plain sentence and the attribution line.
- Commands, inside `nix develop`. Build first with `cargo test --workspace --all-features --no-run`, then run Unit for
  each crate at the same time:
  - **Unit:** `cargo test -p atlas-core --all-features`, `cargo test -p atlas-app --all-features`
  - **Window:** `GSETTINGS_BACKEND=memory cargo test -p atlas-app -- --ignored <name>` in a headless session
  - **Lint:** `cargo fmt --check && cargo clippy --workspace --all-features --all-targets -- -D warnings`
- Every task ends with Unit, its Window tests and Lint passing, then a commit.

## Decisions

- Measured on 2027-01-01 in a release build: all 175 countries decode in 45 ms, and their outlines are 16 MB of points.
  So no file format changes; the menu's counts come from decoding once on a worker, keeping only keys.
- Places that are not chosen go to `World::plain`, which is drawn already. Borders that belong to plain land are not
  drawn.
- A country is **open** (shows units and takes guesses) if it is the only one, if the longer side of its `frame_box`
  is at least `min(180 px, 0.6 × the shorter side of the free map)`, or if it holds a place marked `Answer` or
  `Wrong`. The box is used, not the largest island as in Explore, so that a flight always opens an archipelago. The
  second term does so in small windows.
- The progress id of a unit is `subdivision:UA-43`; that of a quiz region is `subdivision:SVN/Mura`.

## Review Focus

- A flight to an archipelago (Bahamas, Cape Verde) or in a 360 × 300 window: the country is open on arrival, so a click
  never flies forever. (Tasks 2, 5)
- A click on a closed country while a mistake is shown, or after the game: it goes on or does nothing, and never
  flies. (Task 5)
- The projection is another one than Equal Earth: units, countries and plain land all move with it. (Task 1)
- A saved game names a country that the data no longer has, or the file is missing: no crash, the entry is hidden,
  Subdivisions cannot be chosen. (Tasks 4, 6)
- Leaving the game while Explore showed an old map or a selected country: both come back. (Task 5)

---

### Task 1: A world made of units

**Files:** Create `crates/atlas-core/src/unit_world.rs`, `crates/atlas-core/src/dissolve.rs`. Modify `lib.rs`, `model.rs`,
`reproject.rs`, `fixtures.rs`. Test there and in `tests/subdivision_data.rs`.

**Interfaces — produces:**

```rust
// model.rs, in World, #[serde(skip)]
pub parts: Option<Parts>,            // set for a world whose places are units
#[derive(Clone, Debug, PartialEq)]
pub struct Parts {
    /// The chosen countries as places, and all other land in `plain`.
    pub countries: Box<World>,
    /// The country of each unit, by its number there.
    pub home: Vec<PlaceId>,
}
// dissolve.rs
/// One area from several that adjoin: lines that two of them share go away.
pub fn dissolve(polygons: &[&Polygon]) -> Vec<Polygon>;
// unit_world.rs
/// Takes today's world as it comes from its file, and the units of the chosen countries by key.
pub fn unit_world(today: World, chosen: Vec<(String, Units)>) -> World;
/// The units that a game asks: the quiz set if there is one, or else the units.
pub fn asked_units(country: &str, units: Units) -> Vec<Unit>;
/// What to bring into view for a country.
pub fn frame_box(units: &[&Shape]) -> [f32; 4];
```

- `dissolve` cancels each segment with its reverse, chains the rest into rings, and sorts them into outlines and holes
  by the sign of their area. A hole belongs to the smallest outline around it.
- A region of a quiz set has the key `SVN/Mura`, its name from the set, no capital, `label_at` of its largest member,
  and the lowest colour that no region before it that adjoins has.
- A unit becomes a `Place` with its key, name, `facts.capital`, `capital_at`, shape, colour and neighbours, and
  `Status::Special`. The world keeps `features`, and has no disputes, conflicts or `old`.
- `plain` is the same in both worlds. A chosen key that today's world lacks is left out.
- `frame_box` starts with `main_part()` of the unit with the most land and adds others by distance, nearest first. It
  stops at a unit that would make the longer side more than 1.4 times as long, if at least three quarters of the
  units are in already.

- [ ] **Step 1: Write the failing tests.**
  - `areas_that_adjoin_become_one`: two unit squares side by side give one polygon with one ring and area 2; four
    around an empty middle give one outline and one hole; two apart give two polygons.
  - `units_are_places_and_the_rest_is_plain`: with two fixture countries of 2 units each and one that is not chosen:
    4 places, `home == [0, 0, 1, 1]`, 2 countries, 1 plain shape, `PlaceId`s equal to positions.
  - `a_world_of_units_moves_with_its_projection`: in Mercator, `label_at` of a unit, a country and plain land equal
    `project` of their `locate`d originals within 1e-4. This extends `World::into_projection` to `plain` and `parts`.
  - In `subdivision_data.rs`:
    - `slovenia_has_twelve_regions`: 12 units, keys start with `SVN/`, no segment occurs twice within a region, and the
      area of all is that of the 212 within 0.1 %, at every level of detail. Regions that adjoin differ in colour.
    - `countries_are_framed_without_what_is_far_away`: the box holds `label_at` of every unit for `CPV`, `BHS`, `FJI`
      and `IDN`; for `USA` of all but `US-AK` and `US-HI`; for `PRT` of all but the Azores and Madeira (`PT-20`,
      `PT-30`); for `ECU` of all but the Galápagos (`EC-W`). For `RUS` it is narrower than half the map.
- [ ] **Step 2: Run Unit.** Expected: it does not compile.
- [ ] **Step 3: Implement.** If the data test of frames fails for a listed country, adjust 1.4 or three quarters, not
  the list.
- [ ] **Step 4: Run Unit.** Expected: all pass.
- [ ] **Step 5: Commit** "Make a world of the subdivisions of chosen countries".

### Task 2: Draw it, and measure the whole world

**Files:** Modify `crates/atlas-app/src/store.rs`, `map/mod.rs`, `map/gl.rs`, `map/render.rs`, `map/input.rs`,
`map/units.rs`, `bench.rs`, `main.rs`, `docs/performance.md`.

**Interfaces — consumes:** Task 1. **Produces:**

```rust
// store.rs
pub struct Atlas { /* … */ pub countries: Option<Countries> }
pub struct Countries { pub keys: Vec<String>, pub index: SpatialIndex, pub frames: Vec<[f32; 4]> } // by country
/// A world of the units of these countries, or of all that can be played.
pub fn load_units(projection: Projection, countries: Option<&[String]>) -> Result<Atlas>;
// map/units.rs
pub fn is_open(frame: [f32; 4], scale: f32, free: (f32, f32)) -> bool; // the size rule of Decisions alone
impl MapView {
    pub fn is_country_open(&self, id: PlaceId) -> bool; // all three rules
    /// The closed country that was clicked last, and where.
    pub fn clicked_closed(&self) -> Option<(PlaceId, Pt)>;
}
```

**Decisions:**
- `Level::build` makes `places` from the units, and `coasts`, `borders` and `islands` from `parts.countries` if there are
  `parts`. A new mesh `countries` has their fill.
- `GpuLevel` draws the fill of closed countries from `countries` and that of units only in open ones. Lines between
  units of open countries use `Renderer::set_units` and `Frame::units`, with `UnitLines::borders` taking shapes instead
  of `Units`.
- `Frame::coasts` and `bands` have one entry for each country, then one for each plain shape. Coasts take the colour of
  the country. Items of `borders` from plain shapes are skipped.
- Dots: for units of open countries, and for closed countries that are that small. Closed countries have their palette
  colour whatever the marks are, as those of units would tell about progress.
- `click_at` first looks for a closed country with `Countries::index.click`, then for units of open ones.
- `MapView::shows_units` is false for an atlas with `countries`. Everything that compares `(year, list)` of two atlases
  compares `Atlas::shown(&self) -> (Option<i32>, CountryList, Option<&[String]>)` instead: `set_atlas` in `map/mod.rs`,
  and `window.rs`.
- All that can be played are the entries of the index with units, without `OUTDATED`. Chosen ones without units are an
  error.

- [ ] **Step 1: Write the failing tests.**
  - `a_country_opens_when_it_is_large_enough`: a box 1.0 wide, free map 1200 × 700: closed at scale 179, open at 180.
    Free map 360 × 200: open at 120, closed at 119.
  - `all_units_can_be_loaded`: `load_units(EqualEarth, None)` has 173 countries, none of them `CAF` or `COG`, and the
    number of places is the sum of `asked_units`. `Some(&["CAF"])` and `Some(&["VAT"])` are errors.
  - Window, `closed_countries_take_no_guesses` in `map/`: with Europe loaded and a look of open marks at world view, a
    click on Slovenia reports it as closed and `clicked().on == None`; framed by its `frames` entry it is open and a
    click reports a unit.
  - Window, `every_country_opens_when_framed`: for all 173 at 1280 × 720 and at 360 × 300, `is_country_open` holds after
    `Camera::frame`.
- [ ] **Step 2: Run them.** Expected: they do not compile.
- [ ] **Step 3: Implement.** If a country cannot open because of the largest zoom, it counts as open there.
- [ ] **Step 4: Run Unit and the Window tests.** Expected: all pass.
- [ ] **Step 5: Add `--bench-units`.** It loads all units, sets a look with every mark open, prints the time from before
  `load_units` until the first frame that has them, and then runs the usual path.
- [ ] **Step 6: Measure** a release build in a headless session, `--bench-pan` and `--bench-units` taking turns, twice
  each, one at a time so that they do not disturb each other. Add a table to `docs/performance.md` with frame times,
  time to the map, and memory. **Gate:** p50 and p95 are within the spread of `--bench-pan`, and the map is there within
  1 s. If not, and the cause is no plain mistake, stop and show the owner the numbers.
- [ ] **Step 7: Look at it** in light and dark, at world view and with Japan, Slovenia and the USA open.
- [ ] **Step 8: Commit** "Draw a map of subdivisions and measure it".

### Task 3: What is asked

**Files:** Modify `crates/atlas-core/src/setup.rs`, `game.rs`, `ready.rs`, `progress.rs`, and every place that builds a `Setup`.

**Interfaces — produces:**

```rust
pub enum Topic { /* … */ Subdivision }   // id "subdivision"; not in COUNTRIES; group() is None
pub struct Setup { /* … */ pub country: Option<String> } // one country by key, instead of the continents
impl Setup { pub fn has_units(&self) -> bool }           // topics has Subdivision
/// A country whose units can be played. `units` are their keys.
#[derive(Clone, Debug)]
pub struct Playable { pub key: String, pub is_checked: bool, pub units: Vec<String> }
impl Catalog { pub fn of_units(countries: &[Playable]) -> Self }
pub enum Prompt { /* … */ Unit { name: String, country: Option<String> } } // the country if the game has several
```

**Decisions:**
- `has_countries` is true only for topics in `Topic::COUNTRIES`. `can_ask` is false for `Subdivision`.
- With `has_units`, `effective` makes the topics `[Subdivision]`, the year nothing, the list `Everything` and `famous`
  true; with a country also all continents. Without it, `country` becomes nothing.
- `Catalog::new` of a world with `parts` has only its units, with the continents of their country.
- `key`: `subdivision:JPN` for a country, `subdivision:africa+europe` for continents; then the usual parts.
- Only the unit itself answers a question about it.
- With a limit below the number of questions and more than one country, `Game::new` lets countries take turns in an order
  shuffled by the seed, each giving the next of its questions in the order that `shuffle` or `draw` gave them, and then
  shuffles what was taken.

- [ ] **Step 1: Write the failing tests.**
  - `units_are_asked_by_country_or_continent`: `Playable`s of `KEN` (2 units) and `FRA` (3): `available` is 2 for
    `country: KEN`, whatever the continents, 3 for Europe, 5 for all, 0 for `country: XXX`.
  - `keys_of_games_about_units`: `subdivision:KEN`, `subdivision:europe`, `subdivision:KEN:limit-1:lives-3`. A setup
    with topics `[Location, Subdivision]` has the key of `[Subdivision]`. All existing key tests stay as they are.
  - `mistakes_about_units_are_known`: `subdivision:FR-BRE` noted wrong is the only one asked with `Pick::Mistakes`, both
    from `of_units` and from `Catalog::new` of a unit world.
  - `countries_take_turns_when_few_are_asked`: of countries with 100, 3 and 3 units and `limit: 9`, each has 3
    questions, for 20 seeds and for `Random` and `WeakFirst`. Without a limit there are 106. With `limit: 50`, both
    small ones have 3 and the large one 44.
  - `a_unit_names_its_country_only_if_there_are_several`, and `namesakes_elsewhere_are_wrong`: two countries have a unit
    "Eastern"; clicking the other one is `Lost`.
  - `ready_games_have_no_units`: no `Ready::ALL` setup `has_units`.
- [ ] **Step 2: Run Unit.** Expected: it does not compile.
- [ ] **Step 3: Implement**, with `country: None` wherever a `Setup` is built now.
- [ ] **Step 4: Run Unit.** Expected: all pass.
- [ ] **Step 5: Commit** "Ask about the subdivisions of a country or of continents".

### Task 4: Save games, and count without a map

**Files:** Modify `crates/atlas-app/src/settings.rs`, `store.rs`, `played.rs`, `learn_ui.rs`, `window.rs`, `window/game.rs`,
`game_menu.rs`, `crates/atlas-app/data/io.github.yaroslavpanasiuk.Ecumene.gschema.xml`.

**Interfaces — produces:**

```rust
// settings.rs: "game-country", a string, '' by default; "country" in entries of the played games, which may be missing
// store.rs
/// Counted once in the life of the app, on a worker. Nothing if the file cannot be read.
pub async fn playable() -> Option<&'static [Playable]>;
impl Catalogs {
    pub fn of(&self, setup: &Setup) -> &Catalog; // replaces of(year); an empty one while units are not counted
    pub fn with_units(self, countries: &[Playable]) -> Self;
    pub fn has_units(&self) -> bool;
    pub fn playable(&self) -> Vec<(&Playable, &str)>; // with the names of today's countries, in their order
}
```

- Countries without a name in today's world are left out of `with_units`. Decoding frees each country before the next.
- The window asks for `playable` when the menu opens, and when Learn is shown with a game about units in Played Before.
  It keeps the counted catalogs for every later atlas, and then refreshes the games pane.

- [ ] **Step 1: Write the failing tests.**
  - `a_game_about_a_country_survives_saving`: both as the last game and as a played one.
  - `games_from_before_have_no_country`: an entry without "country" gives `country: None` and is not skipped.
  - `games_about_units_wait_until_they_are_counted`: `played::shown` leaves the game out without units and has it with
    them; a game about `XXX` stays hidden and stays in the set.
  - `every_unit_is_counted`: 173 countries; `SVN` has 12 units; `available` for the world equals the places of
    `load_units(.., None)`, and the keys of both are equal as sets.
- [ ] **Step 2: Run Unit.** Expected: it does not compile.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run Unit.** Expected: all pass.
- [ ] **Step 5: Commit** "Save games about subdivisions and count their questions".

### Task 5: Play it

**Files:** Modify `crates/atlas-app/src/window/game.rs`, `game_ui.rs`, `store.rs`, `reminder.rs` (from the reminders plan).

**Interfaces — consumes:** `load_units`, `clicked_closed`, `is_country_open`, `frames`, `Prompt::Unit`, and
`Profile { name, capital, flag }`, `remind`, `mistake` of the reminders. **Produces:** `start_game` plays any setup with
`has_units`.

**Decisions:**
- `Atlas::suits` compares the countries too. `start_game` loads those of the chosen country or continents, always with
  the list of `settings::list`.
- The question shows the name, with the country below it in the class `caption`.
- The view at the start is `frames[0]` for one country and `view_box(&parts.countries, …)` otherwise.
- `click_in_game`: after `skip_lesson`, if a question is asked and `clicked_closed` has a country, fly to its frame,
  widened to hold the clicked point, and judge nothing. The clock goes on.
- A `Profile` of a unit has its capital and no flag. Its name is "Eastern, Ghana" if the game has several countries.
  Translators get "{}, {}" with a comment.
- A mistake flies to the answer also if its country is closed by size, not only if it is out of sight.
- `leave_game` loads the map from before, as after a game on an old map. The selection is looked up in that map only,
  never among units.

- [ ] **Step 1: Write the failing Window tests** in `window/game.rs`:
  - `a_country_is_played`: Ukraine, `lives: None`. All 27 units are places, the view holds its frame, the question has
    no country. Right answers by `Click` on `question().thing` win with 27 points, kept under `subdivision:UKR`, and
    `practice` has `subdivision:UA-43`.
  - `a_closed_country_is_flown_to`: Europe at 1280 × 720 and 360 × 300, one life. A click on Slovenia is no mistake, the
    clock runs, and after the flight Slovenia is open. The same click while a lesson is shown only goes on, and after
    the game does nothing.
  - `a_mistake_names_both_units`: two countries in the game; the explanation has "name, country" and the capital of each
    that has one, no picture, and the answer's country is open after the flight.
  - `a_right_unit_is_followed_by_a_reminder`: the card has the unit, its country, and its capital if known.
  - `the_map_before_comes_back`: from 1914 in Explore, and from today with France selected: year, camera and selection
    are as before, and the atlas has no `countries`.
  - `the_question_fits` also covers the longest unit name with the longest country name at 360 × 300.
- [ ] **Step 2: Run them.** Expected: they fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run Unit and all Window tests of `window::`.** Expected: all pass.
- [ ] **Step 5: Commit** "Play games about subdivisions".

### Task 6: Choose it in the menu, and offer it again

**Files:** Create `crates/atlas-app/src/country_row.rs`, `crates/atlas-app/data/icons/ecumene-subdivisions-symbolic.svg`. Modify
`game_menu.rs`, `learn_ui.rs`, `window/game.rs`, `main.rs`, `data/icons.gresource.xml`, `po/ecumene.pot`, `README.md` if it
lists the games.

**Interfaces — produces:**

```rust
/// A row that chooses one country from a list that can be searched.
pub struct CountryRow { pub root: adw::ComboRow, /* … */ }
impl CountryRow {
    pub fn new(countries: &[(&Playable, &str)], chosen: Option<&str>) -> Self;
    pub fn key(&self) -> Option<String>;
}
/// Such as "32 of 53 countries are not fully checked". Nothing if all are.
pub fn checked_text(setup: &Setup, countries: &[(&Playable, &str)]) -> Option<String>;
```

**Decisions:**
- At the top is an `adw::ToggleGroup`: "Countries and Nature" and "Subdivisions". The latter is insensitive until units
  are counted, and stays so with the tooltip "The file of subdivisions cannot be read" if that fails. If the last game
  was about units, the menu waits for the count, which takes well under a second.
- With Subdivisions, map, topics, nature and list are hidden and keep their values. `Parts` of `visible` decides this.
  Antarctica is hidden.
- "One Country" is a toggle after the continents. Turning it on turns World and the continents off; turning any of them
  on turns it off. With it on, the row Country is shown. Its choices are sorted by `glib::CollationKey` and show the
  number of units; the search is `ComboRow::enable_search` with an expression on the name.
- For one unchecked country the subtitle of the row is "Not fully checked". For continents, `checked_text` stands below
  them.
- "Ask only 50" is a flat button beside the text with the number of questions, there if `has_units`, the limit is
  nothing and more than 200 would be asked. It sets the limit to 50.
- Learn describes a game as "Subdivisions · Japan" or "Subdivisions · Europe", and the second line begins with "Not
  fully checked" or `checked_text`. The icon is `ecumene-subdivisions-symbolic`, drawn in the style of the others.

- [ ] **Step 1: Write the failing tests.**
  - `visible_choices_for_units`: no list, nature, flag or capital; continents are there.
  - `checked_text_counts_what_is_chosen`: nothing for a game about `UKR`; for Africa in the bundled data "35 of 51
    countries are not fully checked" (53 less the two outdated ones).
  - `games_about_units_are_described`, for a country, for Europe with 3 lives, and for an unchecked country.
  - Window, `a_game_about_one_country_is_chosen`: choose Subdivisions, One Country and Japan by the widgets; the text
    says "47 questions", Start begins it, and Played Before has "Subdivisions · Japan". The menu opened again shows the
    same choices.
  - Window, `choices_come_back`: ticked Flag and 1914 are as before after going to Subdivisions and back.
  - Window, `only_fifty_are_asked`: the World offers the button, a click gives "50 of 3,419 questions" in the format that
    the menu uses, with the number taken from the catalog, and the button goes.
  - Window, `the_menu_works_without_the_file`: Subdivisions is insensitive, and a usual game can start.
  - Window, `the_menu_fits` at 360 × 300 with the longest country name.
- [ ] **Step 2: Run them.** Expected: they fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run Unit, all Window tests and Lint.** Expected: all pass.
- [ ] **Step 5: Collect the texts:** `git add` the new files, then `po/update.sh`.
- [ ] **Step 6: Look at it.** Play Japan, Europe and the World with 50 questions, in light and dark, wide and narrow,
  once in Mercator, and by keyboard alone in the menu.
- [ ] **Step 7: Commit** "Choose games about subdivisions in the menu".
