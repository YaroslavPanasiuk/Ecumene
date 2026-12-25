# Map projections

Approved 2026-12-26.

**Why.** To see the world in familiar shapes and compare how projections distort it.

**What.** A "Projection" submenu in the main menu with one marked choice: Equal Earth (default), Robinson,
Winkel Tripel, Natural Earth, Mollweide, Mercator, Gall–Peters, Equirectangular.

- The choice is a setting and is remembered.
- Switching needs no restart. The map stays on the same part of the world at a similar zoom, and the
  selection and side pane stay.
- Conversion runs on a worker thread. The old map stays until the new one is ready.
- Only the chosen projection is kept in memory.
- Mercator ends at about 85° north and south.
- Long edges are split, so that straight borders curve where the projection curves them.
- Everything switches together: shapes, borders, labels, town dots, hit testing and zoom limits.

**Not included.** A rotatable globe, other central meridians, south-up maps.

## Approaches

1. **Convert when loading (chosen).** The world file stays in Equal Earth; the app unprojects and
   projects again. No format change, so monthly data and older apps are unaffected.
2. Store every projection in the file. No conversion, but the file grows about eightfold and needs a new format.
3. Project in the shader. Instant switching, but labels and hit testing need the conversion anyway, and
   single-precision trigonometry is too coarse at 400× zoom.

## Constraints

- `atlas-core` stays free of GTK. `atlas-build` keeps using Equal Earth.
- Default projection: no conversion, so no added start-up time.
