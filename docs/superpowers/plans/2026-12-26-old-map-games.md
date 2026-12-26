# Old Map Games Implementation Plan (step 3 of the game modes, locations)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Choose a year in the game menu and find the states of 1250 BC, 500 BC, 323 BC, 117, 800, 1279, 1492, 1815, 1914 or 1938.

**Architecture:** `Setup` gets a year. `history.ecu` gets the continents of each state and a small index of what can be asked per year, so that the menu can count without unpacking maps. A game on an old map loads that year as the explorer does, and the usual rules apply to its states.

**Tech Stack:** As in the [nature plan](2026-12-26-nature-games.md), which comes first.

**Spec:** `docs/superpowers/specs/2026-12-26-game-modes-design.md`, section "Old maps" and step 3 of "Order of work": locations first. Capitals and flags of old states each have to be checked by hand against Wikipedia (some 580 capitals and 270 flags) and get a plan of their own. The menu must not show them for old maps until then.

## Global Constraints

- All constraints of the nature plan.
- "Where" appears only for 1815, 1914 and 1938. "Count as Countries" and "Nature" are hidden on every old map.
  Hidden choices come back with Today.
- A state is in every continent where at least a twentieth of its land lies, with corrections by hand.
- `history.ecu` stays under 5 MB. It is only read by the app it came with, so its version may go up.
- After the game the map returns to what it was before, also if that was another old year.

## Review Focus

1. The explorer shows 1914 and a game about 1914 starts: it uses the shown map, and afterwards 1914 is still
   there with the same state selected. (Task 3)
2. `history.ecu` is missing: the menu has no "Map" row, and a saved old year counts as Today. (Task 2)
3. A click in the sea right beside a coast, where old states reach past it: ignored, not a mistake. (Task 1)
4. A colony and its ruler have the same colour: the player can still see which one is aimed at. (Task 3)
5. Two states of a year share a name: either is right. (Task 1)

## Files

| File | Change |
|---|---|
| `crates/atlas-core/src/history.rs` | version 2: continents of states, the index |
| `crates/atlas-build/src/history.rs`, `data/history.toml`, `assets/history.ecu` | works out the continents |
| `crates/atlas-core/src/{setup,game,model,continents}.rs` | a year in the setup, catalog of an old world, view |
| `crates/atlas-app/src/{store,settings,game_menu}.rs`, `window/game.rs`, schema | menu, loading, returning |

---

### Task 1: States with continents, and what can be asked

**Interfaces — Consumes:** `Thing`, `Topic`, `Catalog` from the nature plan. **Produces:**

```rust
// history.rs, VERSION = 2
pub struct State { /* as now */ pub continents: Vec<Continent> }
/// What the menu needs: for each year, the continents of each state in order. The section after the years.
pub type Index = Vec<Vec<Vec<Continent>>>;
pub fn index(bytes: &[u8]) -> Result<Index, FormatError>;              // unpacks no map
pub const YEARS_WITH_CONTINENTS: [i32; 3] = [1815, 1914, 1938];

// model.rs: Past gets `pub continents: Vec<Continent>`, filled by Era::into_world.

// setup.rs
pub struct Setup { /* as now */ pub year: Option<i32> }
impl Catalog {
    pub fn new(world: &World) -> Self;                                 // also takes an old world
    pub fn of_year(year: i32, states: &[Vec<Continent>]) -> Self;      // from the index
}
```

On an old map every state is asked for its location, `list`, `famous` and other topics are ignored, and
continents count only for `YEARS_WITH_CONTINENTS`. Keys: `find-places@1914:africa+asia`, `find-places@-500`
without continents, then limit and `no-gray` as always.

The builder takes the continents of a state from the continent outlines of the nature plan: the share of the
area of its land, cut at today's coast, in each; land outside every outline counts for the nearest. A
`continents = [...]` in `data/history.toml` replaces the result; one that matches nothing is an error.

- [ ] **Step 1: Write failing tests:** a round trip with continents; `index` of a file whose maps are damaged
  still reads; a file of version 1 is `Unsupported { found: 1 }`; `of_year` and `new` of the same year agree
  on `available`, `total` and `key` for each continent; keys as above, and all keys for Today unchanged; a
  game on `tiny_era` is won by clicking each state; a click on a state off today's land is `Ignored`;
  namesakes are both right.
- [ ] **Step 2: Real data**, in `tests/history_data.rs`: states per year are 8, 44, 36, 36, 76, 121, 128,
  139, 84, 95; every state of 1815, 1914 and 1938 has a continent; in 1914 the Russian Empire has Europe and
  Asia, the Ottoman Empire has Asia, and Ethiopia has Africa alone.
- [ ] **Step 3:** Implement, then `cargo run --release -p atlas-build -- history --out assets/history.ecu`.
  Read the continents of the three years through and correct them by hand.
- [ ] **Step 4:** `cargo test --workspace --all-features` passes. Commit "Let a game ask about states of earlier years".

### Task 2: Choosing the map in the menu

**Interfaces — Produces:** `settings` key `game-year`, type `i`, default `0`;
`Atlas::catalogs: Catalogs` with `pub fn of(&self, year: Option<i32>) -> &Catalog`, which replaces `Atlas::catalog`.

- First row of the menu: "Map" with Today and the ten years, worded as in the Advanced window (share its
  function). It is missing if `store::has_history()` is false or the index cannot be read.
- On an old map the heading "Countries" reads "States" and offers Location alone, ticked and not changeable.

- [ ] **Step 1: Write failing tests:** a pure `fn visible(year: Option<i32>, topics: &[Topic]) -> Parts`
  (fields `list`, `nature`, `which_ones`, `continents`, `other_topics`) for Today, -500 and 1914; a setup with
  a year survives saving; an unknown year is Today; the summary for 1279 is "121 questions"; switching to an
  old year and back keeps the flags, groups and continents that were ticked.
- [ ] **Step 2:** Implement; run `po/update.sh`; `cargo test -p atlas-app` passes. Commit "Choose the map of a game".

### Task 3: Playing on an old map and coming back

**Interfaces — Changes:** `Atlas::suits(&self, setup: &Setup) -> bool` compares the year, and the list only for Today.

- `start_game` passes `setup.year` to `store::load`. `leave_game` reloads unless the shown atlas has the
  year and list of the settings.
- `gl::Renderer::draw` applies marks on old maps too: `old_map` uses `fill_marked`, inside the same stencil.
- The starting view is the box of the states that take part. The year stays visible on the map.
- Today's faint borders are hidden during a game, as they give hints.

- [ ] **Step 1: Write failing tests:** `suits` for the same year, another year, and Today against each; the
  old year of the explorer survives a game about Today and the reverse, as a pure
  `fn needs_reload(shown: (Option<i32>, CountryList), wanted: (Option<i32>, CountryList)) -> bool`, where the
  list does not matter on an old map.
- [ ] **Step 2:** Implement; `cargo test --workspace --all-features` and `cargo test -p atlas-app -- --ignored` pass.
- [ ] **Step 3: Play it** and take pictures: 500 BC, 1279 and 1914 in Africa; a win, a loss and a quit; start
  from Today, from the same year and from another year, with something selected; light and dark; Mercator.
- [ ] **Step 4:** Describe the games in `README.md` and the metainfo file. Commit "Play on maps of earlier years".
