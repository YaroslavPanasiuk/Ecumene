# Capitals and Flags of Old States Implementation Plan (step 3 of the game modes, second half)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Games on old maps also ask for capitals, in all ten years, and for flags in 1815, 1914 and 1938.

**Architecture:** What is true of a state in a year is kept by hand in `data/old_facts.toml`. A command proposes
entries from Wikidata and Wikipedia, and somebody checks each. A year becomes playable once every one of its states
has a checked entry or a reason for having none. `history.ecu` says which topics each state has, and the menu shows
what is there, so that years can be finished one at a time.

**Tech Stack:** As before: Rust 2024, GTK 4.14, libadwaita 1.7, postcard + zstd, ureq, toml, gettext.

**Spec:** `docs/superpowers/specs/2026-12-26-game-modes-design.md`, section "Old maps" and step 3 of "Order of work".

## What there is to check

Asked from Wikidata on 2026-12-26, with the start and end dates of its statements. "One" means that exactly one value
fits the year.

| Year | States | Capital: any | One | Several | Flag: any | One | Several |
|---|---|---|---|---|---|---|---|
| 1250 BC | 8 | 6 | 2 | 4 | – | – | – |
| 500 BC | 44 | 31 | 23 | 7 | – | – | – |
| 323 BC | 36 | 23 | 16 | 7 | – | – | – |
| 117 | 36 | 19 | 13 | 5 | – | – | – |
| 800 | 76 | 52 | 44 | 8 | – | – | – |
| 1279 | 121 | 86 | 71 | 14 | – | – | – |
| 1492 | 128 | 107 | 88 | 17 | – | – | – |
| 1815 | 139 | 108 | 90 | 16 | 100 | 83 | 10 |
| 1914 | 84 | 79 | 73 | 6 | 79 | 63 | 15 |
| 1938 | 95 | 89 | 82 | 7 | 91 | 75 | 15 |

Many states are there in several years, so these are about 460 different capitals and 190 different flags. "One" does
not mean right: Wikidata gives the Ottoman Empire of 1815 "Fictitious Ottoman flag 3" and the Qing dynasty the capital
"Fengtian Fu", and has no flag that fits Austria-Hungary.

## Global Constraints

- `atlas-core` stays free of GTK. All interface text goes through `tr` or `trf`.
- "Each flag and capital must be the one in use in the year of the map. Many states list several capitals. They are
  checked against Wikipedia and kept by hand in the repository. Unclear ones are left out."
- If it changed during the year, the one that was in use for most of that year counts.
- Flags and capitals of old states appear only in games, not in the pane, the hover card or on the map.
- `history.ecu` stays under 5 MB (now 2.3 MB). It is only read by the app it came with, so its version goes up to 3.
- "Flags that ask for attribution are listed like today's", whatever map is shown.
- Record keys that exist today stay valid, byte for byte. A year gets a topic only when it is complete, as a record
  would otherwise be about a game that still grows.
- A choice appears in the menu only once it works.
- Requests go through `crates/atlas-build/src/http.rs`, which waits when a server asks for it. Its user agent names no
  person.
- Run commands inside `nix develop`. Every task ends with `cargo fmt --check` and `cargo clippy --workspace
  --all-features --all-targets -- -D warnings` without complaints.
- `crates/atlas-app/src/updater.rs` has changes by the owner that are not committed. Do not edit, stage or revert it.
- Commit messages follow the log and end with `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. Two states of a year have the same capital or flag, such as a colony with its ruler's flag: either is right for a
   capital, and the colony is not asked for its flag. (Task 1)
2. The last game had only Flag ticked and the player switches to 500 BC: the menu says what to tick, and Flag is still
   ticked back at Today. (Task 3)
3. A capital is written differently for two states or years ("Beijing", "Peking"): the build refuses it. (Task 2)
4. The file on Commons is replaced, renamed or no longer free: the build fails and names the state, instead of leaving
   the flag out silently. (Task 2)
5. The explorer shows 1914 after a game about flags: the pane of a state shows neither flag nor capital. (Task 1)

## Files

| File | Change |
|---|---|
| `crates/atlas-core/src/{history,model,setup,game,fixtures}.rs` | version 3, facts of old states, questions |
| `crates/atlas-build/src/old_facts.rs`, `data/old_facts.toml` | new: the checked list, its rules, and proposals |
| `crates/atlas-build/src/{history,main}.rs`, `assets/history.ecu` | puts the facts into the file; the command `proposals` |
| `crates/atlas-app/src/{store,game_menu,about}.rs`, `window/game.rs` | topics of each year, credits |
| `README.md`, the metainfo file, `po/` | describe it |

---

### Task 1: Facts in the file, and questions about them

**Files:** Modify `crates/atlas-core/src/{history,model,setup,game,fixtures}.rs`; test there and in `crates/atlas-core/tests/history_data.rs`.

**Interfaces — Produces:**

```rust
// history.rs, VERSION = 3
pub struct State { /* as now */ pub capital: Option<String>, pub flag_png: Option<Vec<u8>> }
pub fn encode(eras: &[Era], credits: &[String]) -> Vec<u8>;

/// What the menu and About need; unpacks no map. Replaces the type alias.
pub struct Index { pub years: Vec<(i32, Vec<Known>)>, pub credits: Vec<String> }
/// What is known of a state: its continents, and what can be asked besides where it is.
pub struct Known { pub continents: Vec<Continent>, pub capital: bool, pub flag: bool }

// model.rs
pub struct Past { /* as now */ pub capital: Option<String>, pub flag_png: Option<Vec<u8>> }
impl Place {
    /// For games: those of the year of the map. `facts.capital` and `flag_png` stay empty on old maps.
    pub fn capital(&self) -> Option<&str>;
    pub fn flag(&self) -> Option<&[u8]>;
}

// setup.rs
impl Catalog {
    pub fn of_year(year: i32, states: &[Known]) -> Self;
    /// The topics about countries that have a question on this map, in the order of `Topic::COUNTRIES`.
    pub fn topics(&self) -> Vec<Topic>;
    /// The setup without what means nothing on this map. Replaces `Setup::effective`.
    pub fn effective(&self, setup: &Setup) -> Setup;
}
```

`Known.flag` follows the rule for today's territories: false if the ruler has the same picture. `about_place`,
`can_ask` and `same_flag` use `capital()` and `flag()`. On an old map, `Catalog::effective` keeps only the ticked
topics that are in `topics()`, or takes Location if that is all there is; the rest stays as in `Setup::effective`. So
a topic that is ticked but hidden never gets into a key or a count. `ALIKE` holds codes; old states are known by name,
so add `pub const ALIKE_OLD: &[&[&str]] = &[]`, which `same_flag` uses if both places have a `past`. Task 4 onwards
fills it.

- [ ] **Step 1: Write failing tests.** In `fixtures.rs`, `tiny_era` gets a capital and a flag for the first state, and
  the same flag for its colony.
  - `history.rs`: a round trip keeps `capital` and `flag_png`; `the_index_needs_no_maps` also checks `Known` and the
    credits; a file of version 2 is `Unsupported { found: 2 }`.
  - `history.rs`: `games_only`: in the world of an old year every `place.facts` is `Facts::default()` and every
    `place.flag_png` is `None`, while `capital()` and `flag()` are there.
  - `setup.rs`: `of_year` and `new` agree on `available`, `total` and `key` for each set of topics; the colony has no
    question about its flag; `topics()` is `[Location]` for a year without facts.
  - `setup.rs`, keys: `"find-places@1914:africa+asia"` and `"find-places@-500"` as today, also with Flag ticked for
    500 BC, and new `"capital@800"`, `"capital+find-places@1492"`, `"flag@1914:africa"`.
  - `game.rs`: `two_states_with_one_capital_are_both_right`; `a_state_with_its_rulers_flag_is_right_for_it`.
- [ ] **Step 2:** `cargo test -p atlas-core` fails to compile.
- [ ] **Step 3:** Implement. In `atlas-build`, pass `None` and `&[]` for now; in `atlas-app`, adapt `Catalogs::new`.
  Rebuild with `cargo run --release -p atlas-build -- history --out assets/history.ecu`.
- [ ] **Step 4:** `cargo test --workspace --all-features` passes, and a game on 1914 still has 84 questions. Commit
  "Let old states have capitals and flags in games".

### Task 2: The checked list and proposals for it

**Files:** Create `crates/atlas-build/src/old_facts.rs`, `data/old_facts.toml`. Modify `crates/atlas-build/src/{history,main,descriptions}.rs`.

**Interfaces — Consumes:** `State.capital`, `State.flag_png`, `flags::fetch(&[String], &Path) ->
Result<HashMap<String, Flag>>`. **Produces:**

```toml
# data/old_facts.toml, with made-up revisions
[complete]            # years whose states all have an entry or a reason
capital = [1914]
flag = [1914]

[[capital]]
of = "Ottoman Empire" # the name on the map, after the corrections of history.toml
years = [1492, 1815, 1914]
name = "Constantinople"
at = [28.96, 41.01]   # longitude and latitude; only for the check
revision = 1392636591 # of the Wikipedia article that it was checked against

[[flag]]
of = "Austria-Hungary"
years = [1914]
file = "Flag of Austria-Hungary (1867-1918).svg"
revision = 1393279654

[[none]]
of = "Free City of Danzig"
topic = "flag"        # or "capital"
years = [1938]
why = "…"
```

```rust
// old_facts.rs
pub fn read() -> Result<List>;
/// Checks the list against the states and fills them in. Returns the credits.
pub fn apply(eras: &mut [Era], list: &List, flags: &HashMap<String, Flag>, on_land: impl Fn(&State, Pt) -> bool) -> Result<Vec<String>>;
/// `atlas-build proposals --year 1914 --topic capital`: prints entries for every state that has none.
pub fn propose(year: i32, topic: &str) -> Result<()>;
```

Rules, each an error that names the state and the year; all are collected and shown together:

- Every `of` is on the map in each of its `years`, and has at most one entry per topic and year.
- In a `complete` year every state has an entry or a `[[none]]`. Entries of years that are not complete are checked
  but not written.
- `flag` is only allowed for 1815, 1914 and 1938.
- `at` lies in the state in that year, or within 50 km of it, as old outlines are coarse.
- Two capitals less than 20 km apart in the same year have the same name.
- Every file is free and on Commons (`flags::fetch` leaves out those that are not).
- No name of a file contains "fictitious", "alleged", "proposed" or "hypothetical".

A proposal is a finished TOML entry with a comment on the line above. The candidates are the statements for P36 and
P41 that fit the year and the fields `capital`, `image_flag` and `flag` of the article's infobox. The comment is `#
agree` if there is exactly one value and both sources have it, else `# choose:` with all values, their dates and their
source.

- [ ] **Step 1: Write failing tests** in `old_facts.rs` with two small eras: one test per rule above; an incomplete
  year writes nothing; credits read `"Flag of Westland, 1914: Ann, CC BY-SA 3.0"`. For proposals, with saved answers
  and no network: a statement ending in 1912 is not proposed for 1914; one value from both sources is `# agree`;
  Vienna and Budapest without dates give `# choose:`; an infobox with `{{plainlist|…}}`, `<br>` and `[[Saint
  Petersburg|Petrograd]]` is read.
- [ ] **Step 2:** `cargo test -p atlas-build old_facts` fails to compile.
- [ ] **Step 3:** Implement. `history::build` calls `apply` after `set_continents`.
- [ ] **Step 4:** `cargo test -p atlas-build` passes; `atlas-build proposals --year 1914 --topic capital` prints 84
  entries. Commit "Propose capitals and flags of old states".

### Task 3: Menu, question and credits

**Files:** Modify `crates/atlas-app/src/{store,game_menu,about}.rs`, `window/game.rs` (uses `Catalog::effective`), `po/ecumene.pot`.

**Interfaces — Consumes:** `Catalog::topics`, `Index.credits`. **Produces:** `Catalogs::credits(&self) -> &[String]`;
`fn visible(year: Option<i32>, ticked: &[Topic], on_map: &[Topic]) -> Parts`, where `Parts::other_topics: bool`
becomes `flag: bool` and `capital: bool`.

- On an old map the ordinary buttons Location, Flag and Capital are shown, each only if the year has it.
  `Form::only_location` goes away. If a year has Location alone, its button is shown ticked and cannot be changed, as
  now.
- What is ticked but hidden is not asked and comes back with a map that has it. If nothing visible is ticked, the last
  line says "Choose what to guess".
- About lists `world.credits` followed by `Catalogs::credits`, on every map.
- The bar makes room for flags if the game has any question about one.

- [ ] **Step 1: Write failing tests:** `visible` for Today, 500 BC with and without capitals, and 1914 with all three;
  `summary` with only Flag ticked on a map without flags is ("Choose what to guess", false), and with Location alone
  on the map counts all states whatever is ticked; a setup with Flag and a year survives saving.
- [ ] **Step 2:** Implement; run `po/update.sh`; `cargo test --workspace --all-features` passes.
- [ ] **Step 3:** Commit "Offer the topics that an old map has". Nothing changes for the player yet, as no year is
  complete.

### Task 4: 1914, the first complete year

**Files:** Modify `data/old_facts.toml`, `crates/atlas-core/src/setup.rs` (`ALIKE_OLD`), `crates/atlas-core/tests/history_data.rs`, `assets/history.ecu`, `README.md`, the metainfo file.

How each year is checked, here and in the later tasks:

1. Run `proposals` for the topic. Read the English Wikipedia article of every state, also of those marked `# agree`,
   and note its revision. For flags, also read the description of the file on Commons.
2. Take the English name that the article uses for the city at that time. Take the seat of government if it differs
   from the residence of the ruler, unless the article calls the residence the capital.
3. Write `[[none]]` with the reason if the article names none, names several without a main one, calls it disputed, or
   if the flag is only a modern reconstruction or a ruler's banner.
4. Make a sheet of all flags with their names, and look at it as a whole: broken pictures, the wrong century, and
   pairs that cannot be told apart at 64 pixels, which go into `ALIKE_OLD`.
5. A second reading by somebody who has not seen the reasons, of every `# choose:` entry and of a tenth of the others.
   If one of the others is wrong, all of them are read again.

- [ ] **Step 1: Write failing tests** over the real file: 1914 has all three topics; Ottoman Empire "Constantinople",
  Russian Empire "Saint Petersburg", Republic of China "Beijing", Brazilian Republic "Rio de Janeiro", Kingdom of
  Italy "Rome"; every flag is a PNG at least 100 pixels wide; `history.ecu` is under 5 MB; the menu's counts are those
  of the game for every topic and continent.
- [ ] **Step 2:** Check 84 capitals and 84 flags as above. Add 1914 to `complete`. Rebuild the file.
- [ ] **Step 3: Play it** and take pictures: flags of 1914 won, capitals of 1914 in Africa lost, all three mixed with
  a limit of 20; light and dark; a narrow window. Afterwards the pane in the explorer shows neither.
- [ ] **Step 4:** Describe it in `README.md` and the metainfo file. Commit "Ask for capitals and flags of 1914".

### Task 5: 1938 and 1815

**Files:** as in Task 4.

- [ ] **Step 1: Failing tests:** 1938: Republic of China has the seat of government of most of that year, Dominion of
  New Zealand "Wellington"; 1815: Ottoman Empire "Constantinople", Russian Empire "Saint Petersburg", and Kingdom of
  Hawaï'i has a capital or a reason.
- [ ] **Step 2:** 1938: 95 states; those that did not change since 1914 only need their year added after a look at the
  dates. Commit "Ask for capitals and flags of 1938".
- [ ] **Step 3:** 1815: 139 states, of which about 40 have no flag in Wikidata. Many had only a naval ensign or none;
  use an ensign only if the article calls it the flag of the state. Commit "Ask for capitals and flags of 1815".
- [ ] **Step 4:** Play one game of flags in each year.

### Task 6: Capitals of 1492, 1279 and 800

**Files:** as in Task 4.

- [ ] **Step 1: Failing tests:** 1492: Ottoman Empire "Constantinople"; 1279: Mongol Empire "Khanbaliq"; 800: Abbasid
  Caliphate "Baghdad"; each year has the topics `[Location, Capital]`.
- [ ] **Step 2:** One commit per year: "Ask for capitals of 1492" (128 states), "… of 1279" (121), "… of 800" (76).
  Travelling courts, as in the Holy Roman Empire, are a reason and not a capital.
- [ ] **Step 3:** Play one game of capitals in each year.

### Task 7: Capitals of 117, 323 BC, 500 BC and 1250 BC

**Files:** as in Task 4, and `docs/performance.md`.

- [ ] **Step 1: Failing tests:** 117: Roman Empire "Rome"; 500 BC: the Achaemenid Empire has a capital or a reason, as
  it had several at once; 1250 BC: Hittites "Hattusa"; each year has the topics `[Location, Capital]`.
- [ ] **Step 2:** One commit per year, as above: 36, 36, 44 and 8 states. Peoples without a state have `[[none]]`. If
  fewer than five states of a year have a capital, leave the year out of `complete` and tell the owner.
- [ ] **Step 3:** Play one game of capitals in each year. Note the size of `history.ecu` and the time to open the menu
  in `docs/performance.md`.
