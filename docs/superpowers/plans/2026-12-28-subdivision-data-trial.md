# Subdivision Data Trial Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax.

**Goal:** `atlas-build subdivisions --trial <dir>` builds the first-level subdivisions of seven countries, checks them,
and writes a page with a picture and a report for each, from which the owner decides whether to go on.

**Architecture:** A new module `subdivisions` in `atlas-build`. A hand-kept TOML file says what each country should
have; borders come from OpenStreetMap at a fixed date, are cut to the app's countries, and are compared with a second
source and Wikidata. Nothing is written into the app's data files.

**Tech Stack:** Rust, `geo` 0.34, `rstar`, `serde`, Overpass API, Wikidata. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-28-subdivision-data-design.md`

**Scope:** Step 1 of the spec's order of work. The lists of all countries, `assets/subdivisions.ecu`, facts, the
licence notices and the monthly job get a second plan after the trial, as its results decide the limits and the size.

## Global Constraints

- `world.ecu`, `history.ecu`, today's borders and the app do not change.
- Countries: `UKR LVA IDN NOR GBR SVN VNM`. Snapshot: `2026-12-01T00:00:00Z`.
- Units expected: Ukraine 27, Latvia 42, Indonesia 38, Norway 15, United Kingdom 4, Slovenia 212, Vietnam 34.
  They were counted in OpenStreetMap on 2026-12-28; each needs a link to an official or encyclopaedic source.
- Limits: gaps and overlaps 0.5% of the country, area 10% from Wikidata's, 90% of the shape shared.
- Every decision in `data/subdivisions.toml` has a `reason` and a `source` link.
- Requests carry nothing personal: only `http::agent()` with its present name. At most one Overpass request at a time.
- Run everything in `nix develop -c …`. Work on the branch `subdivisions`. Commit messages are one plain sentence.

## Review Focus

1. A code used twice, once by a unit that no longer exists (Vietnam's old provinces are `boundary=historic`): only
   the current one counts, and a real duplicate is an error that names the code. (Task 2)
2. A border relation with a missing piece: an error that names the unit, never a shape closed by a straight line.
   (Task 2)
3. The server answers 200 with an error text or a cut-off list: refused, and not kept in the cache. (Task 2)
4. A unit with islands that OpenStreetMap and Natural Earth place differently: all land of the country ends up in
   exactly one unit. (Task 3)
5. The second source is older than a reform: it is reported as a failed check, and the build goes on. (Task 4)

## Files

| File | Holds |
|---|---|
| `data/subdivisions.toml` | the decisions |
| `crates/atlas-build/src/subdivisions.rs` | the list, and the order of the steps |
| `crates/atlas-build/src/subdivisions/osm.rs` | asking OpenStreetMap and joining lines to areas |
| `crates/atlas-build/src/subdivisions/fit.rs` | cutting to the country and filling what is left |
| `crates/atlas-build/src/subdivisions/checks.rs` | the checks |
| `crates/atlas-build/src/subdivisions/page.rs` | the page with pictures |

---

### Task 1: The list

**Files:** Create `data/subdivisions.toml` and `subdivisions.rs`, with tests in it. Modify `main.rs` (`mod` only).

**Interfaces, produced** (`Areas` is `geo::MultiPolygon<f64>` in longitude and latitude, everywhere below):

- `struct List { snapshot: String, country: BTreeMap<String, Country> }`, keyed like the places of the app
- `struct Country { iso: String, level: String, count: usize, sha256: String, drop: Vec<Dropped>, names: BTreeMap<String, String>, strip: Vec<String>, second: Second, approve: Vec<Approved>, reason: String, source: String }`
- `struct Dropped { code, reason, source }`, `struct Approved { check, unit, reason, source }`, all `String`;
  `check` is an id from Task 4 and `unit` is a code, or empty for the whole country
- `struct Second { kind: SecondKind, url: String, sha256: String }`, `enum SecondKind { GeoBoundaries, NaturalEarth }`
- `fn read_list(text: &str) -> Result<List>`

- [ ] **Step 1: Write the failing tests.** `read_list` with a small text for one country:

```rust
#[test]
fn a_decision_needs_a_reason_and_a_source() {
    assert!(read_list(GOOD).is_ok());
    for field in ["reason", "source"] {
        let without: String = GOOD.lines().filter(|l| !l.starts_with(field)).map(|l| format!("{l}\n")).collect();
        assert!(format!("{:#}", read_list(&without).unwrap_err()).contains(field));
    }
    let empty = GOOD.replace("reason = \"Eastern half\"", "reason = \"\"");
    assert!(read_list(&empty).unwrap_err().to_string().contains("AAA"));
}

#[test]
fn unknown_fields_are_refused() {
    assert!(read_list(&format!("{GOOD}\nlevle = \"4\"")).is_err());
}

#[test]
fn the_real_list_has_the_trial() {
    let text = std::fs::read_to_string(crate::repo().join("data/subdivisions.toml")).unwrap();
    let list = read_list(&text).unwrap();
    let counts: Vec<_> = list.country.iter().map(|(k, c)| (k.as_str(), c.count)).collect();
    assert_eq!(counts, [("GBR", 4), ("IDN", 38), ("LVA", 42), ("NOR", 15), ("SVN", 212), ("UKR", 27), ("VNM", 34)]);
}
```

- [ ] **Step 2: Run** `nix develop -c cargo test -p atlas-build subdivisions`. Expected: it does not compile.
- [ ] **Step 3: Implement** with `serde(deny_unknown_fields)`; an empty `reason` or `source` is an error with the key.
  Write the real file. OpenStreetMap levels: Latvia 5 for all 42; Slovenia is whatever its 212 `SI-` relations have (allow
  several levels as `"7 8"`, separated by spaces); the others 4. Norway drops `NO-21` and `NO-22`, as Svalbard and Jan
  Mayen are a place of their own. The second source is geoBoundaries ADM1, with the `gjDownloadURL` that
  `https://www.geoboundaries.org/api/current/gbOpen/<key>/ADM1/` gives, except for Slovenia: there it is Natural Earth
  v5.1.2 `ne_10m_admin_1_states_provinces.geojson`, as geoBoundaries has only two regions.
  `sha256` of the borders stays empty until Task 2.
- [ ] **Step 4: Run** it again. Expected: all pass.
- [ ] **Step 5: Commit** "List the subdivisions of seven countries".

### Task 2: Borders from OpenStreetMap

**Files:** Create `subdivisions/osm.rs`. Modify `http.rs`, `data/subdivisions.toml` (checksums).

**Interfaces.** Consumed: `List`, `Country`. Produced:

- `http::kept(key: &str, cache: &Path, fetch: impl FnOnce() -> Result<Vec<u8>>) -> Result<Vec<u8>>`: like `daily`, but
  the copy never gets old. `fetch` must check the answer, as only what it returns is kept
- `struct Unit { code: String, name: String, qid: String, geom: Areas }`
- `osm::query(iso: &str, levels: &str, snapshot: &str) -> String`
- `osm::parse(json: &[u8]) -> Result<Vec<Unit>>`, sorted by code
- `osm::fetch(key: &str, country: &Country, snapshot: &str, cache: &Path) -> Result<Vec<Unit>>`

The query, which worked on 2026-12-28 for Slovenia and Latvia (about 11 MB each, no open rings):

```
[out:json][timeout:170][date:"2026-12-01T00:00:00Z"];
relation["boundary"="administrative"]["admin_level"~"^(5)$"]["ISO3166-2"~"^LV-"];out geom;
```

- [ ] **Step 1: Write the failing tests** with small answers made by a helper `answer(relations)`:
  - `lines_in_any_order_and_direction_become_rings`: a square from three ways, one reversed, has area 1.
  - `inner_rings_are_holes_and_several_outer_rings_are_parts`: an outer 4 × 4 with an inner 1 × 1, and an outer 1 × 1
    elsewhere, have area 16 and two polygons. A way with an empty role counts as outer.
  - `an_open_ring_is_an_error`: the message contains the code, here `AA-1`.
  - `a_code_that_is_there_twice_is_an_error`: the message contains the code.
  - `an_answer_with_a_remark_is_refused`: `{"remark":"runtime error: Query timed out","elements":[]}` fails with
    "timed out"; so does an answer without elements.
  - `names_prefer_english`: `name:en`, then `name`. The Wikidata id is empty if there is none.
  - In `http.rs`, `what_fails_is_not_kept`: after a `kept` whose `fetch` fails, a second one with the same key calls
    its own `fetch`; after one that worked, a third does not.
- [ ] **Step 2: Run** them. Expected: they fail to compile.
- [ ] **Step 3: Implement.** Join ways by equal end points, compared as integers of 1e-7 degrees. Where more than two ways
  meet at a point, close a ring as soon as it returns to its start. An inner ring belongs to the smallest outer one
  around it. `fetch` posts to `https://overpass-api.de/api/interpreter` through `http::send`, with a time limit of 180 s for this
  request, and runs `parse` before anything is kept. The checksum is over the `elements` written again by `serde_json`,
  because the rest of the answer has the time of asking. An empty `sha256` prints the one found; a wrong one is an error.
- [ ] **Step 4: Run** them. Expected: all pass.
- [ ] **Step 5: Add a test that needs the network**, `#[ignore = "needs the network"]`, `the_trial_has_the_listed_units`: for
  every country, `fetch` less `drop` has `count` units, and `UKR` has `UA-43` and `UA-40`. Run it with
  `nix develop -c cargo test --release -p atlas-build the_trial_has -- --ignored`, and enter the checksums. If a count
  differs, find out why and correct the list with a source; never change a number only to pass.
- [ ] **Step 6: Commit** "Read borders of subdivisions from OpenStreetMap".

### Task 3: Fitting them to the country

**Files:** Create `subdivisions/fit.rs`. Modify `history.rs`: `km2` becomes `pub(crate)`.

**Interfaces.** Consumed: `Unit`. Produced:

- `struct Fitted { geoms: Vec<Areas>, gaps: f64, overlaps: f64 }`; `geoms` in the order of the units, `gaps` and `overlaps` as
  shares of the country's area before anything was filled or separated
- `fit::fit(country: &Areas, units: &[Unit]) -> Result<Fitted>`

- [ ] **Step 1: Write the failing tests** with squares. In each, the parts together have the area of the country and none
  overlap, both within 1e-6; a helper `is_exact(country, &fitted)` checks that.
  - `units_are_cut_at_the_coast`: units that reach past the country lose what is outside; `gaps` is 0.
  - `a_strip_goes_to_the_unit_with_the_longest_border_on_it`: a strip along two units of unequal height.
  - `an_island_without_a_unit_goes_to_the_nearest`.
  - `where_units_overlap_the_smaller_keeps_the_land`: as `history::separate` does it; `overlaps` is the shared part.
  - `a_unit_outside_the_country_is_an_error`: the message contains its code.
- [ ] **Step 2: Run** them. Expected: they fail to compile.
- [ ] **Step 3: Implement** in this order: intersect, measure, separate, then give each connected piece of what is left to
  a unit. For the nearest edge use an `RTree` of lines as in `history::fill_islands`. Leave out pieces under 1e-9 square degrees.
- [ ] **Step 4: Run** them. Expected: all pass.
- [ ] **Step 5: Extend the network test** as `real_units_fill_their_country`: with the shapes of `world::drafts()`,
  `is_exact` holds for all seven, here within 1e-4 of the area. Points: (34.10, 44.95) Simferopol is in `UA-43`,
  (33.52, 44.60) Sevastopol in `UA-40`, (10.75, 59.91) Oslo in `NO-03`, (106.70, 10.78) Ho Chi Minh City in `VN-SG`.
  Print the time for each country. If all seven take over ten minutes, say so in the report of Task 5.
- [ ] **Step 6: Commit** "Fit subdivisions to the borders of their country".

### Task 4: The checks

**Files:** Create `subdivisions/checks.rs`. Modify `wikidata.rs`.

**Interfaces.** Consumed: all above. Produced:

- `wikidata::Subdivision { name: String, area_km2: Option<f64>, population: Option<u64>, ended: bool, capital: Option<String>, capital_at: Option<(f64, f64)> }`
  and `wikidata::subdivisions(qids: &[String], cache: &Path) -> Result<HashMap<String, Subdivision>>`, in longitude and
  latitude. It uses `P2046`, `P1082`, `P576`, `P36` and the English label, and `parse`'s rules for ranks and dates
- `enum Check { List, Date, Cover, Area, Shape, Name, Capital }` with `id()`: `list`, `date`, `cover`, `area`, `shape`,
  `name`, `capital`
- `struct Finding { check: Check, unit: String, message: String, approved: bool }`
- `struct Input<'a> { country: &'a Country, units: &'a [Unit], fitted: &'a Fitted, facts: &'a HashMap<String, Subdivision>, second: &'a [Areas] }`
- `checks::check(input: &Input) -> Result<Vec<Finding>>`, `checks::name(unit: &Unit, input: &Input) -> String`
- `checks::second(second: &Second, key: &str, cache: &Path) -> Result<Vec<Areas>>`

- [ ] **Step 1: Write the failing tests.** `a_good_country_has_no_findings`, then one test for each row, which changes
  only what the row says and expects exactly that finding:

| Check | Change | Finding |
|---|---|---|
| list | `count` is 3 and there are 2 units | one, for the country |
| date | `ended` is true | for the unit |
| cover | `gaps` 0.006; and none at 0.004 | for the country |
| area | Wikidata says 112 for 100 km²; and none for 109 | for the unit |
| shape | 85% shared with the best partner; and none at 95% | for the unit |
| name | two units with one name; a unit without any | for each unit |
| capital | it is in the other unit | for the unit |

  Also: `what_is_not_known_is_a_finding` (no Wikidata id, or no area there: `area`, with "unknown" in the message);
  `an_approved_finding_stays_visible` (`approved` is true, and it is still returned); `an_approval_that_fits_nothing_is_an_error`;
  `names_lose_the_word_for_their_type` (`strip = [" Province"]` makes "An Giang Province" "An Giang", but two units that
  would then share a name keep theirs; an entry in `names` wins over everything).
- [ ] **Step 2: Run** them. Expected: they fail to compile.
- [ ] **Step 3: Implement.** The share of a shape is the area of the intersection by that of the union, with the area
  in the second source that gives most. Cut the second source to the country first, or its coast would count. Names come from
  `names`, then Wikidata's English label, then OpenStreetMap's name. Areas in km² use `history::km2`.
- [ ] **Step 4: Run** them. Expected: all pass.
- [ ] **Step 5: Commit** "Check subdivisions against Wikidata and a second source".

### Task 5: The page

**Files:** Create `subdivisions/page.rs`. Modify `subdivisions.rs`, `main.rs`, `README.md`.

**Interfaces.** Consumed: all above. Produced:

- `struct Done { key: String, name: String, units: Vec<Unit>, fitted: Fitted, names: Vec<String>, facts: HashMap<String, Subdivision>, findings: Vec<Finding>, second: Vec<Areas>, points: [usize; 3], seconds: f64 }`;
  `points` counts those of `topology::build_shapes` at each level of detail
- `page::page(done: &[Done], snapshot: &str) -> String`, one HTML file without scripts or outside links to files
- `subdivisions::trial(out: &Path) -> Result<()>`, called by `atlas-build subdivisions --trial <dir>`

- [ ] **Step 1: Write the failing tests:**
  - `the_page_names_what_failed`: it has the country, the message of an open finding, and the approved one marked "approved".
  - `text_is_escaped`: a unit called `<b>&` appears as `&lt;b&gt;&amp;`.
  - `a_country_is_checked_only_without_open_findings`: "Checked" or "Unchecked" in its heading.
- [ ] **Step 2: Run** them. Expected: they fail to compile.
- [ ] **Step 3: Implement.** For each country: "Checked" or "Unchecked", the count, the source of the list, an SVG,
  the findings, and a table of all units with code, name, capital, area, Wikidata's area and share of the shape. The SVG
  is 900 wide, scales longitude by the cosine of the middle latitude, fills neighbours in different shades, writes names where they
  fit and as a tooltip everywhere, and draws the second source as a thin dashed red line. A summary comes first: a row for each
  country, the total of points, and an estimate for the whole world (points per unit × 3,600 × 8 bytes, before compression). Credit
  "© OpenStreetMap contributors, ODbL" and the second sources at the end. One country that fails does not stop the others: its
  error is shown in place of its picture, and the command exits with 1.
- [ ] **Step 4: Run** all tests: `nix develop -c cargo test --workspace --all-features`. Expected: all pass.
- [ ] **Step 5: Build the page** with `nix develop -c cargo run --release -p atlas-build -- subdivisions --trial target/subdivisions`,
  open it, and look at each country. Add the command to `USAGE` and to "Develop" in the README.
- [ ] **Step 6: Commit** "Show the trial of subdivisions on a page".

### Task 6: Review with the owner

- [ ] **Step 1: Work through the open findings.** Correct what is wrong in the list, and approve what the second source or
  Wikidata has wrong, each with a reason and a link. Leave unclear and political ones open.
- [ ] **Step 2: Commit** the decisions as "Decide what the trial of subdivisions found".
- [ ] **Step 3: Stop and show the owner** the page, the open cases, the estimated size, the time it took, and proposed limits
  for the checks. Going on with all countries needs a yes, and then a plan of its own.
