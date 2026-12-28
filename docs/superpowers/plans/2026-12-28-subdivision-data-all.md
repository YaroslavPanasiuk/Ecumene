# Subdivision Data for All Countries Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax.

**Goal:** `assets/subdivisions.ecu` has the first-level subdivisions of every country, and says for each place of the
map whether its data is checked, unchecked, none, or found under another country.

**Architecture:** The trial's module `subdivisions` in `atlas-build` grows from 7 countries to all. A helper proposes
list entries where ISO 3166-2 and OpenStreetMap agree; the rest is decided by hand. A new module in `atlas-core` holds
the file format, with one compressed section per country, so that an app can unpack a single country.

**Tech Stack:** Rust, `geo` 0.34, `serde`, `postcard`, `zstd`, Overpass API, Wikidata. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-28-subdivision-data-design.md`

**Scope:** Steps 2 to 5 of the spec's order of work. Not in it: anything the app shows, installing the file with the
app (`flake.nix`) and its credit in About. Those come with the layer, as nothing reads the file before.

## Global Constraints

- `world.ecu`, `history.ecu`, today's borders and the app do not change.
- Snapshot of OpenStreetMap: `2026-12-01T00:00:00Z`. At most one Overpass request at a time, all answers cached.
- Requests carry nothing personal: only `http::agent()` with its present name.
- Limits, set by the owner: gaps 2.5%, 80% of the shape shared. Unchanged: overlaps 0.5%, area 10%, capital 0.02°.
- Every decision in `data/subdivisions.toml` has a `reason` and a `source` link. The reason is true for that country.
- The file is at most 10 MB. If it is larger, the finest level of detail is dropped.
- `atlas-core` stays free of GTK.
- Run everything in `nix develop -c …`. Work on the branch `subdivisions`. Commit messages are one plain sentence.
- **Stop and ask the owner** only for political or unclear cases, collected into one list in Task 7.

## Decisions this plan makes

**Very small countries.** The owner allows them as an exception. A place under 1,000 km² that is not `Checked` straight
from the proposed entry becomes `none`, without work by hand. So Andorra may keep its parishes, while Monaco, whose
areas are incomplete in OpenStreetMap, has none. By ISO and size this can concern: Andorra, Antigua and Barbuda,
Bahrain, Barbados, Dominica, Grenada, Kiribati, Liechtenstein, Maldives, Malta, Marshall Islands, Micronesia, Monaco,
Nauru, Palau, Saint Kitts and Nevis, Saint Lucia, Saint Vincent, San Marino, Seychelles, Singapore, Tonga, Tuvalu.
The size is that of the shape on the map, not Wikidata's: that says 10 km² for Bosnia and Herzegovina.

**Places with a government of their own that few recognise.** They are places of their own on the map, and the spec
uses the divisions of the recognised state. So that state's units are fitted to its shape joined with theirs:

| Country | Joined with |
|---|---|
| Georgia | Abkhazia, South Ossetia |
| Cyprus | Northern Cyprus |
| Moldova | Transnistria |
| Somalia | Somaliland |

Kosovo gets its own seven districts, and Serbia's list has none there. Western Sahara has none. Both are for the owner
to confirm in Task 7. Crimea and Sevastopol are in Ukraine on the map, as in the trial.

**Territories.** The other 60 or so places without codes in ISO, such as Gibraltar, Guam or Antarctica,
are `none`. Greenland, Taiwan and others that have codes are treated like countries.

**A clean match is not a decision.** In 169 countries one level of OpenStreetMap has exactly ISO's units, 2,815 of
them. 29 countries have two levels in ISO, and in some of those the upper one is only geography. Provisional
decisions, each to be confirmed with a source:

| Countries | Units | Why |
|---|---|---|
| Malawi, Uganda, Ireland, Philippines | 28 districts; 136 districts and cities; 26 counties; 82 provinces and Metro Manila | regions or provinces above them have no government |
| Equatorial Guinea, Guinea-Bissau, Cape Verde, Dominican Republic | 8 provinces; 8 regions and Bissau; 22 municipalities; 31 provinces and the capital | the same |
| Iceland, Lithuania, Estonia | municipalities, 60 municipalities, 78 municipalities | the units above were for statistics or lost their government |
| France | 13 regions with Corsica | the overseas ones are places of the map |
| Serbia | districts and Belgrade, without those in Kosovo | the level that covers all of it |
| Bangladesh, Belgium, Burkina Faso, Czechia, Spain, Fiji, Guinea, Italy, Sri Lanka, Morocco | the upper level | it has a government, or officials of the state |

Iceland, Lithuania and Estonia may be better with the upper level, as counties are what people know. If the law of
the country still names them as units, they win. Morocco's units are cut to its shape, without Western Sahara.

**Level and codes do not agree** in these, and each needs a look at the present law: Algeria, Angola, Azerbaijan,
China, Ethiopia, Gambia, Greece, Hungary, Iraq, Libya, Mali, Mauritius, Netherlands, Palestine, Peru, Portugal, São Tomé
and Príncipe, South Korea, Thailand, United States, Uzbekistan. Algeria, Angola, Burkina Faso, Burundi, Iraq and
Mali are known or suspected to have been reformed since 2020, so ISO's count is no evidence for them.

## Review Focus

1. A country was reformed, and ISO, OpenStreetMap and the comparison are all from before: the count is compared with a
   source on the present law, and a unit that ended according to Wikidata is a finding. (Tasks 3 and 4)
2. A country lies on both sides of 180°, such as Russia, Fiji or the USA: no unit gets land or a strip on the wrong
   side, and areas are right. (Task 2)
3. A border shared by two places, such as Famagusta in Cyprus and Northern Cyprus: the unit stays whole. (Task 2)
4. The file is cut off, or from a later version: an error, never a crash or half a country. (Task 5)
5. Overpass is busy or refuses for an hour: finished countries stay cached, and the next run goes on from there.
   (Task 3)

## Files

| File | Holds |
|---|---|
| `data/subdivisions.toml` | the decisions for all countries |
| `crates/atlas-build/src/subdivisions.rs` | the list, the order of the steps |
| `crates/atlas-build/src/subdivisions/propose.rs` (new) | entries for the list from ISO and OpenStreetMap |
| `crates/atlas-build/src/subdivisions/watch.rs` (new) | what changed in the sources since the list was made |
| `crates/atlas-build/src/subdivisions/{osm,fit,checks,page}.rs` | as in the trial |
| `crates/atlas-core/src/subdivisions.rs` (new) | the format of the file |
| `crates/atlas-core/tests/subdivision_data.rs` (new) | tests of the finished file |
| `assets/subdivisions.ecu` (new) | the data |

---

### Task 1: What the trial left open

**Files:** Modify `subdivisions.rs`, `subdivisions/{osm,checks,page}.rs`, `wikidata.rs`, `data/subdivisions.toml`.

**Interfaces — produces:**
- `Finding { check, unit, message, amount: Option<f64>, approved: bool, why: Option<(String, String)> }`, `why` being
  the reason and source of its approval.
- `Approved` gains `amount: Option<f64>`.
- `Country` gains `capitals: BTreeMap<String, String>`, names by code.
- `wikidata::Subdivision` gains `capitals: Vec<(String, Option<(f64, f64)>)>`, all that are equally good.

- [ ] **Step 1: Write the failing tests**
  - `osm::a_hole_with_an_island_stays_in_the_land_around_it`: outer 0–10, hole 2–8, outer 4–6 give an area of 68.
  - `osm::a_line_with_an_unknown_role_is_an_error`: role `exclave` fails, and the error has the code and the role.
  - `osm::former_units_are_not_asked_for`: the query contains `"boundary"="administrative"`.
  - `checks::an_area_that_fits_before_the_cut_is_fine`: 36 km² in Wikidata, 36 before and 56 after gives no finding.
    With 50 before and 56 after there is one.
  - `checks::an_approval_does_not_cover_what_got_worse`: a share approved at 37 is approved at 36, not at 20. An
    approval without an amount does not cover a finding that has one, and the other way round.
  - `checks::several_capitals_are_a_finding`: two of equal rank give one under `capital`; naming one in `capitals`
    removes it.
  - `checks::shares_have_a_decimal`: 0.798 reads "79.8%".
  - `page::an_approval_says_why`: the page has the reason, the link, and each dropped unit with its reason.
- [ ] **Step 2: Run** `cargo test -p atlas-build -- subdivisions`. Expected: these 8 fail.
- [ ] **Step 3: Implement.** A hole belongs to the smallest outer ring that contains it and is larger. An approval covers
  an amount up to 2 percentage points worse for shares and covers, and 2% worse for areas. The area check passes if
  the area before or after the cut is within 10%, as the owner accepted distortion at frontiers.
- [ ] **Step 4: Run the tests and the trial.** Expected: tests pass. Slovenia has fewer than its 46 open findings, and no
  other country more than before, except capitals. Add amounts to the approvals. Name Kendari for Southeast Sulawesi. Replace the
  link for Riau's area by a page that states it.
- [ ] **Step 5: Commit** "Judge subdivisions by what the trial showed".

### Task 2: Countries of every kind

**Files:** Modify `subdivisions.rs`, `subdivisions/fit.rs`.

**Interfaces — produces:**
- `List` gains `second: Vec<Second>`, used by countries that name none (Natural Earth), and
  `none: Vec<Without { places: Vec<String>, reason, source }>`.
- `Country` gains `with: Vec<String>` (keys of places its shape is joined with), `kind: String`,
  `kinds: BTreeMap<String, String>` (types by code), and `quiz: BTreeMap<String, Vec<String>>` (joined sets).
- `pub fn missing(list: &List, places: &[String]) -> Vec<String>`: places that are in no country, `with` or `none`.

- [ ] **Step 1: Write the failing tests**
  - `a_place_is_in_the_list_once`: a key that is both a country and in `none` or in a `with` is an error naming it.
  - `every_place_is_accounted_for`: `missing` returns the one place left out.
  - `a_unit_across_two_places_stays_whole`: two squares joined by `with`, and a unit over both, give one area.
  - `fit::land_on_both_sides_of_the_date_line_stays_apart`: a country at 175–180 and −180–−175 with a unit on each side
    gives each its own half; `is_exact` holds.
  - `a_quiz_set_has_every_unit_once`: a unit missing from it or in two groups is an error with its code.
- [ ] **Step 2: Run.** Expected: they fail.
- [ ] **Step 3: Implement**, then add the four `with` entries, `second` and `none` from the decisions above.
- [ ] **Step 4: Run the tests and the trial.** Expected: pass; the seven countries are unchanged.
- [ ] **Step 5: Commit** "Let subdivisions reach into places with their own government".

### Task 3: Proposed entries

**Files:** Create `subdivisions/propose.rs`. Modify `main.rs` (`subdivisions --propose <file>`), the list.

**Interfaces — produces:** `pub fn propose(iso: &Iso, osm: &[Tagged], known: &List) -> Vec<Proposal>`, with
`Proposal { key, iso, level, count, kind, kinds, strip }`. ISO comes from a pinned release of Debian's `iso-codes`
(file `iso_3166-2.json`, with a checksum), OpenStreetMap from one Overpass request for tags only.

- [ ] **Step 1: Write the failing tests:** `the_level_with_exactly_the_iso_units_is_proposed`;
  `two_levels_in_iso_are_not_proposed`; `a_country_in_the_list_is_not_proposed`; `the_most_frequent_type_is_the_kind`,
  the others going to `kinds`.
- [ ] **Step 2: Run.** Expected: they fail.
- [ ] **Step 3: Implement.** Proposed entries say only what is true: "ISO 3166-2 and OpenStreetMap have the same units
  at one level", with the link `https://en.wikipedia.org/wiki/ISO_3166-2:XX`.
- [ ] **Step 4: Compare the counts** with Wikipedia's "List of administrative divisions by country", which is kept
  separately from ISO. Each difference goes to Task 4 and is not proposed.
- [ ] **Step 5: Add the entries and fetch the borders**, one country at a time in the background, filling `sha256`.
  A refusal stops nothing: the next run goes on. Expected: about 150 countries, none with an open ring; those that fail
  go to Task 4.
- [ ] **Step 6: Commit** "List the subdivisions of countries on which the sources agree".

### Task 4: Entries by hand

**Files:** Modify `data/subdivisions.toml`.

- [ ] **Step 1: Decide the 29 countries with two levels**, by the table above. Each reason names the law or the
  government of the units, with a link.
- [ ] **Step 2: Decide the 21 where codes do not agree**, and what Tasks 3's steps 4 and 5 left. The count is that of
  the present law. Units without a code in OpenStreetMap are named by their relation: `Country` gains
  `relations: BTreeMap<String, u64>`, code to relation id, with a test `a_unit_can_be_named_by_its_relation`. Made-up
  codes begin with the country's and an `x`, such as `AZ-xBA`, so that ISO will never use them.
- [ ] **Step 3: Add Slovenia's 12 statistical regions** as its quiz set, from Eurostat's table of municipalities and
  NUTS 3 regions.
- [ ] **Step 4: Run** `subdivisions --trial`. Expected: every country builds, `missing` is empty.
- [ ] **Step 5: Commit** "Decide the subdivisions of the other countries".

### Task 5: The file

**Files:** Create `crates/atlas-core/src/subdivisions.rs`. Modify `lib.rs`, `subdivisions.rs`, `page.rs`, `main.rs`.

**Interfaces — produces:**

```rust
pub enum State { Checked, Unchecked, None, Within(String) }
pub struct Entry { pub place: String, pub state: State, pub units: u32 }
pub struct Index { pub date: String, pub entries: Vec<Entry>, pub credits: Vec<String> }
pub struct Unit {
    pub key: String, pub name: String, pub local_name: Option<String>, pub kind: String, pub qid: String,
    pub capital: Option<String>, pub capital_at: Option<Pt>, pub population: Option<u64>, pub area_km2: Option<f64>,
    pub neighbours: Vec<u16>, pub shape: Shape, pub color: u8,
}
pub struct Units { pub units: Vec<Unit>, pub quiz: Vec<(String, Vec<u16>)> }
pub fn encode(index: &Index, countries: &[Units]) -> Vec<u8>;
pub fn index(bytes: &[u8]) -> Result<Index, FormatError>;
pub fn decode(bytes: &[u8], place: &str) -> Result<Units, FormatError>;
```

- [ ] **Step 1: Write the failing tests:** what is encoded is decoded again; `index` unpacks no country; a place that
  is `Within` another, or has none, is an error that says so; every prefix of a file is an error and never a panic; a
  later version is `Unsupported`; a neighbour or quiz position out of range is refused.
- [ ] **Step 2: Run** `cargo test -p atlas-core -- subdivisions`. Expected: they fail.
- [ ] **Step 3: Implement** with magic `ECUSUBD\0`, version 1, and the sections of `history.rs`. `area_km2` is that before
  the cut only if it fits Wikidata's, otherwise Wikidata's. `local_name` is OpenStreetMap's `name` if it differs.
  Colours are chosen like those of countries, so that neighbours differ.
- [ ] **Step 4: Add the command** `subdivisions --out <file>`. It fails if a place is missing or a country cannot be
  built. `--trial` writes one page per country and an index sorted by open findings, as one page would be about 30 MB.
- [ ] **Step 5: Build twice from the cache.** Expected: the same bytes, at most 10 MB.
- [ ] **Step 6: Commit** "Write the subdivisions of all countries into a file".

### Task 6: Work through the findings

**Files:** Modify `data/subdivisions.toml`.

- [ ] **Step 1: Look at the picture of every country**, largest first. Pictures show what no check does, such as a unit
  that got its neighbour's land.
- [ ] **Step 2: Correct the list, or approve with an amount, a reason and a link.** What the comparison or Wikidata has
  wrong is approved only if a third source says so. Try geoBoundaries as another comparison where it is not
  copied from OpenStreetMap; 81 of its 198 countries are.
- [ ] **Step 3: Set very small countries that are still open to `none`.** Leave others open and `Unchecked`.
- [ ] **Step 4: Commit** after each continent: "Check the subdivisions of Africa", and so on.

### Task 7: Tests of the finished data, and the owner

**Files:** Create `crates/atlas-core/tests/subdivision_data.rs`, `assets/subdivisions.ecu`. Modify `README.md`.

- [ ] **Step 1: Write the tests:** every place of `world.ecu` is in the index once; the file is at most 10 MB; keys are
  unique; names are unique within a country; the list's counts match; these places are in these units: Simferopol
  UA-43, Sevastopol UA-40, Sukhumi GE-AB, Tiraspol MD-SN, Kyrenia CY-06, Hargeisa SO-WO, Oslo NO-03, Ho Chi Minh City
  VN-SG, Anadyr RU-CHU, Honolulu US-HI, Ajaccio FR-20R.
- [ ] **Step 2: Run them, first without the file.** Expected: they fail. Build the file; they pass.
- [ ] **Step 3: Add to the README** the command, and the credit "© OpenStreetMap contributors, ODbL 1.0" for this file.
- [ ] **Step 4: Check the licences.** Read the ODbL on collective databases and what the CC BY-SA parts ask for. The
  finding goes to the owner with links. It is an engineer's reading, not legal advice.
- [ ] **Step 5: Commit** "Add the subdivisions of all countries". **Stop and show the owner** the pages, how many
  countries are checked, unchecked and none, the size, and one list of political and unclear cases, with Kosovo, Western
  Sahara and the four joined countries first.

### Task 8: Watching for changes

**Files:** Create `subdivisions/watch.rs`. Modify `main.rs`, `.github/workflows/data.yml`.

**Interfaces — produces:** `pub fn changes(list: &List, now: &[Tagged], ended: &[String]) -> Vec<String>`, sentences for
the report; command `subdivisions --watch <report.md>`, which appends to the report.

- [ ] **Step 1: Write the failing tests:** a new code, a code that is gone, and a unit that ended in Wikidata each give
  one line with the country and code; decided differences give none; no change gives an empty list.
- [ ] **Step 2: Run, implement, run.** One Overpass request for tags only, and one kind of request to Wikidata.
- [ ] **Step 3: Add it to the monthly job** after "Build and check" with `continue-on-error: true` and a time limit of 10
  minutes. It writes to the report for the issue, and never touches `out/world.ecu` or the exit code of the build.
- [ ] **Step 4: Run it locally.** Expected: an empty list, or real changes since the snapshot.
- [ ] **Step 5: Commit** "Report changes of subdivisions every month".

After Task 8: `cargo fmt --check`, clippy with `-D warnings`, the whole suite, and the network tests. Then the final
review of the branch by a fresh reviewer.
