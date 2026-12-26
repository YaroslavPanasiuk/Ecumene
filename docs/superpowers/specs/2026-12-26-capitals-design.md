# Capital of the selected country

Approved 2026-12-26.

**Why.** To see where a country's capital is, not only what it is called.

**What.** Selecting a place marks its capital with a small star and its name.

- It goes when the selection does. Hovering is unchanged.
- The star shows whenever the place is drawn as a shape, not while it is only a dot.
- The name goes on whichever side has room. It is left out if it would cover the place's own name.
- One capital per place, the one the pane names. Without a known position there is no star.
- It is in the right spot in every projection.
- The monthly report lists capitals without a position; nothing is guessed, and it does not stop publishing.

**Not included.** Capitals of places that are not selected, several capitals per country, clicking the star.

## Approaches

1. **A third section at the end of the world file (chosen).** Apps already installed ignore it and keep
   getting data; new apps read older files as having no positions.
2. A field in `Facts`. Simpler to read, but changes the format, which cuts installed apps off from data.
3. Looking positions up when a place is selected, or a list kept by hand. The first needs the network, the
   second goes stale.

## Constraints

- `FORMAT_VERSION` stays 1.
- Positions come from Wikidata (P625 of the P36 value) and belong to the capital that is named.
- The bundled file gets positions now, with its other contents unchanged.
