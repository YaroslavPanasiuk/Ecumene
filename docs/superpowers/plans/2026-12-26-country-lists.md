# Country lists: implementation plan

**Goal:** choose which list of countries the map follows.

**Architecture:** `World::showing(list)` turns a projected world into one with only the places of a list. The
app applies it in `Atlas::new`, so that drawing, hit testing, search and the game follow.

**Spec:** `docs/superpowers/specs/2026-12-26-country-lists-design.md`

## Review focus

- Hong Kong, Macao: the border inside joined land is gone at every level of detail and in every projection.
- Denmark with Greenland: its name and the flight to it still go by Denmark itself.
- A dispute about a whole place that is off the list can still be clicked and does not point at nothing.
- Changing the list with something selected never selects something else.
- Best scores from before are kept, and lists do not share scores.

## Tasks

- [x] **1. Lists** (`atlas-core/src/lists.rs`, `model.rs`): `CountryList::{ALL, id, from_id, has}`,
  `World::showing(self, CountryList) -> World`, `World::plain: Vec<Shape>`, `Shape::main: Option<[f32; 4]>`.
  Tests with the small world, and with the real one: 249, 193, 195 and 203 places.
- [x] **2. App** (`store.rs`, `settings.rs`, schema, `window.rs`, `window/game.rs`, `game_ui.rs`, `map`):
  key `country-list`, default `iso-3166`; `Atlas::new(world, projection, list)`; plain land is drawn;
  `score_key(mode, chosen, list)` adds a part except for `Everything`.
- [x] **3. Choice** (`advanced.rs`), translations, README, metainfo.
- [x] **4. Check** with all tests, clippy, fmt, and the running app.
