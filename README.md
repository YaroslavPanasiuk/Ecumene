# Ecumene

A political world map for GNOME. It can show every country, dependency, territory and disputed area, works
offline, and refreshes its data once a month.

- Hover over a place for the essentials, click it for details and to see where its capital is.
- Choose what the map shows under Layers, on the map: add seas, lakes, rivers, mountains and famous natural places.
- Turn on Subdivisions there and zoom in to see states, provinces and the like, with their names. Click one for its
  capital, population, area and neighbours. Where the data is not fully checked, the details say so.
- Turn off country borders there to see all land in one colour.
- Choose which countries it shows there: those with an ISO code, only UN members, all states and more.
- Choose between eight map projections there, from Equal Earth to Mercator.
- Go back in time: turn on History and choose one of fifteen years from 1250 BC to 1989 on the timeline, which always
  says what the year stands for, such as "Before the First World War". Each state has a short description, and its
  capital and flag where they are known, flags only from 1815 on. Where it is unclear when a flag was in use, the
  details say so. A state that you opened stays open in every year in which it exists. Borders before 1815 are estimates.
- Play a game: under Learn, start a usual one with a click, or practise your mistakes. Under Custom Game there,
  choose everything yourself in one of three tabs. Under Countries, find countries by name, flag or capital, on one
  continent or all of them, until the first mistake. Or find the states of one of the fifteen earlier years, in
  twelve of them also by capital, and from 1815 on by flag. Under Nature, find seas, bays, straits, lakes, rivers,
  peaks, ranges, deserts and famous places. Under Subdivisions, find the states, provinces and the like of one country, of continents or of the world; it
  says how many of the countries are not fully checked. Set a time limit
  for each question and a number of lives if you like, or unlimited ones. After a mistake the answer is shown for
  five seconds, and for flags also the flag of the place that you clicked; click the map or press Space to go on
  sooner. Every combination has its own best score and best time. Sounds can be turned off in the menu.
- Play it again: Learn keeps every game that you played, each once, with its best score. Change its settings, or
  remove it from the list.
- Practise: the game remembers which questions you got right and wrong. It can ask what you know less sooner, or
  only your mistakes until you have learnt them. With Repeat Mistakes, any game asks what you missed again and ends
  once you got everything right.
- See what you know: under Learn, the map shows from yellow to green how well you know each country by location,
  flag or capital. One is known after ten right answers, and a mistake takes away two thirds of its score. Click one to
  play a game about its continent.
- Share a device: add a profile in the menu, and everyone has their own progress, best scores and games under Learn. A
  button there says who is playing and lets someone else go on.
- The map fills the window. It has no top bar and no close button: move it by the edge of the switch between Explore
  and Learn, and close it with Ctrl+W or in the menu. Ctrl+1 and Ctrl+2 choose the mode, Ctrl+H turns on History.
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
# needs a display and an audio device
GSETTINGS_BACKEND=memory cargo test -p atlas-app -- --ignored
cargo run --release -p atlas-build -- build --out assets/world.ecu
cargo run --release -p atlas-build -- history --out assets/history.ecu
cargo run --release -p atlas-build -- descriptions      # fetches the texts about old states that are missing
# the first run reads the borders of all countries slowly, about an hour, and keeps them in .cache
cargo run --release -p atlas-build -- subdivisions --out assets/subdivisions.ecu
# pages with pictures of the subdivisions, and what their checks found; --only UKR for one country
cargo run --release -p atlas-build -- subdivisions --trial target/subdivisions
```

| | |
|---|---|
| `crates/atlas-core` | the data model, world file, projection, hit testing and search |
| `crates/atlas-build` | turns the sources into a world file |
| `crates/atlas-app` | the app |
| `data` | corrections, disputes, conflicts, geography, subdivisions and states of earlier years, kept by hand |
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
- **Correct a state of an earlier year:** edit `data/history.toml`, or its text in `data/descriptions.toml` with
  `edited = true`. Then run the `descriptions` command if it has another article, and the `history` command.
- **Correct or add a capital or flag of an earlier year:** edit `data/old_facts.toml`, then run the `history`
  command. A flag whose source does not say when it was in use gets `undated = true`; games never ask for it.
  `cargo run --release -p atlas-build -- proposals --year 1914 --topic flag` prints entries to check for states that
  have none.
- **Correct the subdivisions of a country:** edit `data/subdivisions.toml`, look at it with `subdivisions --trial`,
  then run `subdivisions --out`. The monthly job reports in the same issue if the sources changed since, but never
  changes the list.

## Licences

The code is under GPL-3.0-or-later. The data comes from:

- borders, seas, lakes, rivers and mountains: [Natural Earth](https://www.naturalearthdata.com), public domain
- facts, and some heights, lengths and positions of natural places: [Wikidata](https://www.wikidata.org), CC0
- subdivisions of countries, in `assets/subdivisions.ecu`: borders © [OpenStreetMap](https://www.openstreetmap.org/copyright)
  contributors, cut to the outlines of the app and simplified; facts from Wikidata. This file, and only this one, is
  under the [Open Database License 1.0](https://opendatacommons.org/licenses/odbl/1-0/). `data/subdivisions.toml` and the
  command `subdivisions` are the method by which it was made. It is compared with Natural Earth,
  [geoBoundaries](https://www.geoboundaries.org) and Eurostat, but has nothing from them except those outlines.
- flags: [Wikimedia Commons](https://commons.wikimedia.org); the app lists those that ask for attribution
- heads of state and government: Wikipedia's
  [list of current heads of state and government](https://en.wikipedia.org/wiki/List_of_current_heads_of_state_and_government),
  CC BY-SA 4.0
- borders of earlier years: adapted from [Cliopatria](https://github.com/Seshat-Global-History-Databank/cliopatria),
  CC BY 4.0. They were corrected, simplified, extended to today's coasts, and replaced by today's borders where those
  are the same.
- descriptions of states: adapted from Wikipedia, CC BY-SA 4.0. They are the first two sentences of each article,
  some of them changed; the app links to the article. The changed texts are under the same licence.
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
