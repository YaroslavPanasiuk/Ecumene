# Geography layers and the Advanced window

Approved 2026-12-26 in conversation. Items marked **(call)** were settled while writing this up.

**Why.** To explore the physical world as well as the political one, showing only what one wants to see.

## What

**Advanced window.** "Advanced…" in the main menu opens a window with a switch for everything the map can
show. Changes apply at once and are remembered.

```
┌──────────── Show on Map ──────────── ✕ ┐
│ Political                              │
│  Country Names                    (●)  │
│  Disputed Areas                   (●)  │
│  Conflict Areas                   (●)  │
│ Geography                              │
│  Seas and Oceans                  (○)  │
│  Lakes                            (○)  │
│  Rivers                           (○)  │
│  Mountains                        (○)  │
│    Peaks and ranges                    │
│  Famous Places                    (○)  │
│    Deserts, canyons, waterfalls, …     │
└────────────────────────────────────────┘
```

- Geography starts off, so the map looks as before until someone asks for more.
- "Show Conflict Areas" moves here from the menu. Projection stays in the menu. **(call)**
- Country Names and Disputed Areas are new switches, because the window should hold everything. **(call)**

**Layers.**

| Layer | Contains | Drawn as |
|---|---|---|
| Seas and Oceans | oceans, seas, gulfs, bays, straits | italic name |
| Lakes | lakes, reservoirs | filled like the sea, italic name |
| Rivers | rivers | thin blue line, italic name |
| Mountains | peaks; ranges | triangle, name and height; italic name |
| Famous Places | canyons, waterfalls, capes, islands and other natural sights; deserts | small diamond and name; italic name |

- Only natural places. Nothing built by people, except reservoirs, which are lakes on the map. **(call)**
- The greatest show at world view, more while zooming in. Country names win when names collide.
- **Hover:** a card with name, kind and, if known, height, length or area. Lakes react on their surface,
  rivers and markers near them, everything else on its name. **(call)**
- **Click:** selects the country underneath, as now.
- **Search:** finds features by name, says what kind they are, turns on their layer, flies there and names
  the feature in the accent colour until the next click. A dispute found by search turns on Disputed Areas.
- Red and grey areas stay visible over lakes.
- Works offline and in every projection. Never shown during a game, so that it gives no hints.

**Not included.** Pages about features in the side pane, terrain shading, outlines of seas and ranges,
game modes for features, facts updated every month.

## What counts as famous

Natural Earth's importance rank is the start. It is uneven: an obscure Bolivian hill ranks with Kilimanjaro,
Mount Fuji far below, and only four waterfalls exist. So `data/geography.toml`, kept by hand, renames,
re-ranks, drops and adds features, and holds lengths and areas. Famous Places come mostly from this list.

## Approaches

1. **A fourth section at the end of the world file (chosen).** Older apps ignore it, as they did capitals.
2. A separate file in the app only. Simpler to publish, but corrections would need an app release.
3. Map tiles from a server. Far more detail, but needs the network.

For the switches, a submenu of check marks was considered; the owner chose a window.

## Constraints

- `FORMAT_VERSION` stays 1; the first three sections keep their exact bytes.
- A geography section that this version of the app cannot understand counts as missing, so that kinds added
  later never cut an installed app off from new data.
- Data downloaded from before this change has no geography. The app then uses that of its bundled file.
- New sources are pinned files. The monthly job asks no new service.
- `atlas-core` stays free of GTK. All interface text goes through `tr` or `trf`.
- The data file stays under 15 MB, panning at 60 frames per second with every layer on, and memory grows
  by at most 25 MB. **(call)**
