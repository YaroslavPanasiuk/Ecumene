# Map projections implementation plan

**Goal:** Choose the map's projection from the main menu.

**Architecture:** `atlas-core` gains a `Projection` enum and a conversion of a whole `World`. The app reads
the world file again on a worker, converts it, builds the needed level of detail and then swaps everything
at once. `Camera` knows its projection, which gives the extent, zoom limits and detail level.

**Spec:** `docs/superpowers/specs/2026-12-26-projections-design.md`

## Constraints

- `atlas-core` has no GTK. `project` and `unproject` stay as Equal Earth for `atlas-build`.
- The default projection is not converted.
- Mercator ends at 85.0511°.

## Review focus

- Points on the date line and the poles, where rounding puts them just off the globe.
- Clicking several projections quickly: the last one wins.
- Data updated while a conversion runs: neither the update nor the choice is lost.
- A flight in progress when the projection changes.
- An unknown name in the settings: Equal Earth.

## Task 1: Projections (`atlas-core/src/project.rs`)

`enum Projection` with `ALL`, `id() -> &'static str`, `from_id(&str) -> Self`, `project(lon, lat) -> Pt`,
`nearest(Pt) -> (f64, f64)` (always answers, by bisection), `extent() -> Pt`.

- [x] Tests: published values for each projection; `nearest` inverts on a 15° grid; every point of the grid is
  inside `extent`; corners give a finite answer; ids round trip and unknown ids give Equal Earth.
- [x] Implement, commit.

## Task 2: Converting a world (`atlas-core/src/reproject.rs`)

`World::into_projection(self, Projection) -> World`. Edges longer than 1° are split evenly in degrees, from the
same end whichever way they run, so that shared borders stay shared.

- [x] Tests: Equal Earth leaves the world as it was; long edges are split and lie on the true curve; an edge gives
  the same points both ways; date line and poles stay on the globe's edge; boxes, labels and towns follow;
  the real world stays sound, and known cities hit the same country in every projection.
- [x] Implement, commit.

## Task 3: Map and camera (`atlas-app/src/map`)

`Camera { center, scale, projection }`, `Camera::fit(size, projection)`, `zoom(size)`,
`into_projection(self, projection, size)` (same middle and local scale; the whole globe stays whole).
`MapView::start_in(projection)`, `camera_in(projection)`, `set_atlas(atlas, first: Option<(usize, gl::Level)>)`.

- [x] Tests: the camera keeps its middle and local scale; a whole view stays whole; limits follow the extent.
- [x] Implement, commit.

## Task 4: Setting, menu and loading (`store.rs`, `window.rs`, schema)

String key `projection` with choices, default `equal-earth`; radio submenu on `win.projection`.
Each load takes a number and only the latest is shown.

- [x] Test: the schema's choices are exactly `Projection::ALL`.
- [x] Implement; update README, metainfo and `po/ecumene.pot`.
- [x] Run tests, clippy and fmt; look at every projection in the running app; commit.
