# Ecumene: design

Date: 2026-12-25. Status: approved 2026-12-25.

Name: Ecumene, subtitle "Political World Map". Repository: `git@github.com:YaroslavPanasiuk/Ecumene.git`.

Items marked **(call)** are proposals made while writing this up, not things the owner asked for.

## Intent

A native GNOME-style desktop app for exploring the political world as it is now: every country,
dependency, territory and disputed area, plus who holds what in current conflicts. It works offline,
stays light on memory and CPU, and refreshes monthly. It will later gain a country-guessing game.

Assumed audience: the owner first, built so that it could be published later. **(call)**

## Goals

- All countries, dependencies, territories and disputed areas are visible and clickable, however small.
- Basic facts on hover; detailed facts in a side pane on click.
- Conflict control in red, plain disputes in grey, distinguishable at a glance.
- Full function with no network, from first launch.
- Monthly data refresh without a new app release.

## Non-goals

- The guessing game (later project; see "Room for the game").
- Exact front lines, daily updates, military units, or event feeds.
- Satellite imagery, street-level detail. (Historical maps came later, with a design of their own.)
- Commercial use of DeepState data, or any use without their permission.

## Failure even if it works

- An estimated control area looks like a surveyed front line.
- Old conflict data looks current.
- A failed update leaves the map broken or missing a country.
- The app uses CPU while nothing is happening.

## Approaches

| Approach | Trade-off |
|---|---|
| App processes the sources itself | Nothing to host, but a source format change needs an app update |
| **Monthly GitHub job builds one data file (picked)** | App stays simple and sources can be fixed centrally; needs a public repository and occasional attention |
| Owner edits every update by hand | Most accurate, but a monthly chore |

The owner picked the GitHub job, and shaded areas over showing towns only.

## What the user sees

```
┌ Search ──────────── Ecumene ────────── ☰ ┐
│                             │ Fiji        │
│     map: scroll to zoom,    │ Capital     │
│     drag to pan             │ Population  │
│       ┌──────────────┐      │ Government  │
│       │ Fiji         │      │ Languages   │
│       │ Suva · 0.9 M │      │ Currency …  │
│       └──────────────┘      │             │
│ ▨ conflict  ▨ disputed      │ As of …     │
└─────────────────────────────┴─────────────┘
```

**Map.** Scroll or pinch to zoom, drag to pan; keyboard: arrows, plus, minus, Escape to close the
pane. Labels appear with zoom. Places too small to hit get a dot of constant screen size. Projection:
Equal Earth, so country sizes are honest. **(call)** Follows the system light or dark style.

**Hover.** Flag, name, status, capital, population. Over a shaded area: area name, holder, "approximate".

**Pane, for a place.** Flag, official and common name, status and sovereign, capital, population, area,
government type, head of state and of government, languages, currency, GDP, calling code, internet
domain, time zones, neighbours (clickable), related disputes and conflicts (clickable), data date.
Missing facts are omitted rather than shown empty. On narrow windows the pane becomes an overlay.

**Pane, for a dispute.** Claimants, who controls it, short neutral summary, recognition where relevant.

**Pane, for a conflict.** Parties, who holds the clicked area, source link, last edit date of the source.

**Search.** Matches common, official and alternative names, and disputed areas; picking one flies to it.

**Menu.** Check for updates now, automatic updates on or off, show or hide conflict areas, about and credits.

## Colours

- **Neutral, muted fills** for ordinary countries; neighbours differ. No red or grey in this palette,
  so those two always carry their meaning.
- **Red: wars and conflicts.** Areas in an active conflict held by someone other than the recognised
  government. Land the recognised government holds keeps its ordinary colour.
  Several non-government holders in one conflict get different shades of red. **(call)**
- **Red stripes:** contested or besieged places.
- **Grey hatching: disputed only.** Claimed by more than one party, without active fighting.
- **Red wins over grey** where both apply. Crimea is therefore red while that war is active. **(call)**
- **Outdated conflict data** (source not edited for 6 months) is drawn in faded red and labelled
  "outdated" on hover and in the pane.
- Meaning never relies on colour alone: conflict is soft-edged shading, disputes are hatched with a
  crisp edge, and both are named on hover.

## Borders and naming

- Internationally recognised borders are the base, always drawn on top of shading. Crimea is Ukraine.
- UN members and observers are the reference for "recognised". Kosovo, Taiwan and Western Sahara
  get their own clickable entries with their recognition status. Palestine, a UN observer state, is a normal
  entry. **(call)**
- Changed by the owner on 2026-12-28: Abkhazia and South Ossetia are parts of Georgia, Transnistria of Moldova,
  Northern Cyprus of Cyprus, and Somaliland of Somalia, as most states recognise. They are hatched as
  disputes that can be clicked. The map of 1989 shows Cyprus whole for the same reason.
- Base shapes: Natural Earth 1:10m (public domain; 258 areas, plus 99 disputed areas).
- The newest Natural Earth release dates from 2022 and is out of date in places: it still lists Artsakh
  and Hans Island. A hand-kept corrections file in the repository adds, removes, renames, reclassifies
  or reshapes entries. The first version is checked entry by entry against current sources.

## Conflict areas

- Source: Wikipedia's "detailed map" data modules, which list towns, coordinates and a marker per holder.
  First set: Ukraine, Sudan, Myanmar, Yemen, Israel/Palestine, Mali, Syria, Somalia, Libya, Central
  African Republic, Lebanon. All of these were found on 2026-12-25.
- Marker conventions differ between modules, and some use variables rather than plain icon names. Each
  conflict has a small config file: module name, parties, marker-to-party table, area of interest, and
  whether the conflict is active. Unknown markers are ignored and counted, never guessed.
- Modules are read as data by a restricted parser. Their code is never executed.
- Shading: each point of land inside the area of interest takes the holder of the nearest town, limited
  to a maximum distance so empty land is not claimed; results are clipped to land and lightly smoothed.
- Town dots appear at high zoom. Bases, airports and similar markers are not displayed.
- Adding or ending a conflict means editing a config file in the repository, not releasing the app.
- DeepState may replace the Ukraine source if the owner gets written permission that covers
  redistribution. Its terms currently forbid passing API data on, so nothing uses it until then.

## Facts

Wikidata (CC0), keyed by stable identifiers, covering the fields listed above. The corrections file can
override any field. Flags come from Wikimedia Commons, checked for reuse terms, and ship in the data file.

## Monthly job

Runs on the 1st of each month in GitHub Actions, and on demand:

1. Fetch facts and conflict modules; load pinned Natural Earth shapes and the corrections.
2. Build shapes at three detail levels with shared borders kept consistent, and conflict areas.
3. Check the result. Stop if any place disappears without a matching correction, a required field
   (name, status) is missing, a shape is invalid, a conflict's held area changes by more than 25%, over 5%
   of its markers are unknown, or population changes by more than 20%. **(call: thresholds)**
4. Publish a versioned, compressed data file, its checksum and a small manifest as a GitHub release.
5. On failure, publish nothing and open an issue saying what failed. The owner fixes the config, or
   re-runs with an explicit approval for that change.

A failure in one conflict source keeps that conflict's previous data, with its old date, and lets the
rest publish; an issue is still opened.

GitHub pauses scheduled jobs in repositories without recent activity, so the job records each run in the
repository. **(call)**

## App updates

- A complete data file ships with the app.
- While open, the app checks the manifest if the last successful check was over 30 days ago. On a
  metered connection it waits.
- It downloads in the background, verifies checksum and format version, then swaps the file in
  atomically. The previous file is kept, and used if the new one fails to load.
- Failures are silent for automatic checks and shown as a toast for manual ones.
- The app contacts only GitHub and sends no personal data.
- If a new format is unsupported, the app keeps its data and says an app update is needed.

## Technical shape

- Rust, GTK 4 and libadwaita. Chosen for low memory use and native look; Python uses more memory and an
  embedded web map far more. **(call)**
- One Cargo workspace:
  - `atlas-core`: data model, file format, projection, hit testing, search. No GTK.
  - `atlas-app`: windows, map widget, pane, updater.
  - `atlas-build`: the monthly job.
- The data file is a compact binary read into memory once, with shapes already projected and simplified.
- The map widget draws through GTK's scene graph on the GPU, caches geometry per detail level, and
  redraws only on pan, zoom, hover change, style change or new data.
- Hit testing uses a spatial index and exact shape checks. Priority: conflict area, disputed area, place.
  Clicking a shaded area still links to the country underneath.
- Nix flake for development and builds. Flatpak packaging is a later step. **(call)**
- Interface text is translatable; English ships first. **(call)**

## Targets **(call)**

Measured in a release build on the owner's machine:

- Idle: no redraws and about 0% CPU.
- Memory: under 200 MB resident with the world loaded.
- Start to visible map: under 1 second.
- Panning and zooming: smooth at 60 frames per second.
- Data file: under 15 MB.

If GTK's own overhead makes the memory target unrealistic, report the measured split before changing it.

## Licences

Data derived from Wikipedia is CC BY-SA 4.0, with credit and links to each source page. Conflict data is
kept as a separate section of the data file so that licence is clearly scoped. The credits page lists
Natural Earth, Wikidata, Wikipedia and Commons. Code licence: GPL-3.0-or-later. **(call)**

## Room for the game

`atlas-core` exposes places, shapes and hit testing with no dependence on the pane or hover card, and the
map widget reports clicks without deciding what they do. No game code or interface is added now.

## Testing

- Core: projection, hit testing (enclaves such as Lesotho, date-line places such as Fiji, tiny states),
  search, and file format round trips.
- Job: parser tests on saved module samples, each check triggered by a deliberately broken input, and
  shading on small invented maps.
- Data: every UN member and observer, every ISO 3166-1 code and every listed dispute exists and is clickable.
- Updater: offline, corrupt file, wrong checksum, unsupported format, interrupted download.
- App: launched and exercised by hand under Hyprland, with the targets measured.

## Order of work

1. Data model, base shapes, corrections and a first data file.
2. Map widget: draw, pan, zoom, hover, click.
3. Facts, pane and search.
4. Disputes and conflict shading.
5. Monthly job, checks and in-app updates.

Each step ends in something that runs.

## Left to the builder

Exact palette values, label placement, simplification tolerances, shading distance and smoothing, library
choices within Rust, and the internal layout of the data file.

## Needed from the owner

- A public GitHub repository before step 5; steps 1 to 4 need none.
- Optionally, a permission request to DeepState.
