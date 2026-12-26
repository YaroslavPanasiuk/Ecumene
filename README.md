# Ecumene

A political world map for GNOME. It shows every country, dependency, territory and disputed area, works
offline, and refreshes its data once a month.

- Hover over a place for the essentials, click it for details and to see where its capital is.
- Add seas, lakes, rivers, mountains and famous natural places under Advanced in the menu.
- Turn off country borders there to see all land in one colour.
- Choose between eight map projections in the menu, from Equal Earth to Mercator.
- Play a game: find places by name, on one continent or all of them, until the first mistake.
- **Red** marks land in an active conflict that the recognised government does not hold. Red stripes are
  contested. Faded red means that the source has not been edited for six months.
- **Grey hatching** marks land that is claimed by more than one side without active fighting.

**Areas of control are estimates.** Each point of land is given to whoever holds the nearest town on
Wikipedia's maps, up to a set distance. They are not front lines and must not be used for safety decisions.

## Install

With Nix:

```sh
nix run github:YaroslavPanasiuk/Ecumene
nix profile install github:YaroslavPanasiuk/Ecumene
```

The app contacts only GitHub, to look for new map data. That can be turned off in the menu.

## Develop

```sh
nix develop
cargo run --release -p atlas-app
cargo test --workspace --all-features
cargo test --release -p atlas-build -- --ignored        # needs the network
cargo test -p atlas-app -- --ignored                    # needs a display
cargo run --release -p atlas-build -- build --out assets/world.ecu
```

| | |
|---|---|
| `crates/atlas-core` | the data model, world file, projection, hit testing and search |
| `crates/atlas-build` | turns the sources into a world file |
| `crates/atlas-app` | the app |
| `data` | corrections, disputes, conflicts and geography, kept by hand |
| `po` | translations; `po/update.sh` collects new texts |

See [the performance notes](docs/performance.md) for measurements.

## Map data

A [monthly job](.github/workflows/data.yml) builds the data, checks it against the month before and
publishes it as a release. If something looks wrong it opens an issue labelled `data`. The issue lists the
ids to approve: start the job by hand and paste them if the change is real.

- **Add a conflict:** add a file to `data/conflicts`, like the ones there. It names Wikipedia's map module,
  the parties, and what each marker means. Markers without a meaning are counted and reported, never guessed.
- **End a conflict:** set `active = false` in its file.
- **Correct a place, name, border or fact:** edit `data/corrections.toml`.
- **Correct a dispute:** edit `data/disputes.toml`.
- **Correct or add a mountain, river, lake, sea or famous place:** edit `data/geography.toml`, then run
  `cargo run --release -p atlas-build -- geography --into assets/world.ecu`.

## Licences

The code is under GPL-3.0-or-later. The data comes from:

- borders, seas, lakes, rivers and mountains: [Natural Earth](https://www.naturalearthdata.com), public domain
- facts, and some heights, lengths and positions of natural places: [Wikidata](https://www.wikidata.org), CC0
- flags: [Wikimedia Commons](https://commons.wikimedia.org); the app lists those that ask for attribution
- heads of state and government: Wikipedia's
  [list of current heads of state and government](https://en.wikipedia.org/wiki/List_of_current_heads_of_state_and_government),
  CC BY-SA 4.0
- areas of control: adapted from these Wikipedia modules, CC BY-SA 4.0. The adapted areas in the world file
  are under the same licence.
  - [2023 Sudanese Clashes detailed map](https://en.wikipedia.org/wiki/Module:2023_Sudanese_Clashes_detailed_map)
  - [Central African Republic Civil War detailed map](https://en.wikipedia.org/wiki/Module:Central_African_Republic_Civil_War_detailed_map)
  - [Israeli-Palestinian conflict detailed map](https://en.wikipedia.org/wiki/Module:Israeli-Palestinian_conflict_detailed_map)
  - [Lebanese insurgency detailed map](https://en.wikipedia.org/wiki/Module:Lebanese_insurgency_detailed_map)
  - [Libyan Civil War detailed map](https://en.wikipedia.org/wiki/Module:Libyan_Civil_War_detailed_map)
  - [Mali War detailed map](https://en.wikipedia.org/wiki/Module:Mali_War_detailed_map)
  - [Myanmar Civil War detailed map](https://en.wikipedia.org/wiki/Module:Myanmar_Civil_War_detailed_map)
  - [Russo-Ukrainian war detailed map](https://en.wikipedia.org/wiki/Module:Russo-Ukrainian_war_detailed_map)
  - [Russo-Ukrainian war overview map](https://en.wikipedia.org/wiki/Module:Russo-Ukrainian_war_overview_map)
  - [Somali Civil War detailed map](https://en.wikipedia.org/wiki/Module:Somali_Civil_War_detailed_map)
  - [Syrian Civil War detailed map](https://en.wikipedia.org/wiki/Module:Syrian_Civil_War_detailed_map)
  - [Yemeni Civil War detailed map](https://en.wikipedia.org/wiki/Module:Yemeni_Civil_War_detailed_map)
