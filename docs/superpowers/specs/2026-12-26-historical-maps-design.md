# Historical maps

Approved 2026-12-26 in conversation. Items marked **(call)** were settled while writing this up.

**Why.** To browse the world of earlier times and learn what its states were. Later, a guessing game
should be able to use the same maps. The first design listed historical maps as a non-goal; this replaces
that line.

## What

**The maps.** 1250 BC, 500 BC, 323 BC, AD 117, 565, 800, 1279, 1492, 1650, 1783, 1815, 1880, 1914, 1938 and 1989.
Each shows one year. (565, 1650, 1783, 1880 and 1989 were added on 2026-12-27.)

**Choosing one.** A new section at the top of the Advanced window:

```
┌──────────── Show on Map ──────────── ✕ ┐
│ History                                │
│  Map                         [Today ▾] │
│  Today's Borders                  (○)  │
│    Faint lines over an old map         │
│ Political …                            │
│ Geography …                            │
└────────────────────────────────────────┘
```

- "Map" lists Today, then the years from oldest to newest.
- An old map replaces today's countries. "Today's Borders" is off at first and can only be changed while
  an old map is shown.
- Both choices are remembered, like the others in this window. **(call)**
- While an old map is shown, its year is always visible on the map, so it is never taken for today's.

**States.**

- Hover: name and dates.
- Click: the side pane with name, dates, ruler if any, description, and a link to the Wikipedia article.
- The description is the first two sentences of the English Wikipedia article.
- Colonies and dependencies have the colour of their ruler. Only real rulers count. Members of loose
  groups, such as the Holy Roman Empire or the Greek and Chinese states, keep their own colours. **(call)**
- Land without a recorded state is plain and neutral. It has no text and does not react.

**Together with the rest of the app.**

- Today's disputes, conflicts, capitals and facts are not shown on old maps.
- Seas, lakes, rivers, mountains and famous places work as before, with today's names. **(call)**
- "Country Names" and "Country Borders" also apply to old maps. **(call)**
- Search finds the states of the map shown, and natural features. **(call)**
- Every projection works. Changing the map keeps the view and closes the side pane. **(call)**
- The game always uses today's map. An old map comes back when the game ends.
- If the file with the maps is missing or damaged, the section is unavailable and the rest works. **(call)**

**Not included.** A timeline or animation, years in between, the historical game, flags, capitals,
rulers' names, battles, and translated names or descriptions.

## Data

**Borders:** [Cliopatria](https://github.com/Seshat-Global-History-Databank/cliopatria), CC BY 4.0, pinned
to one version with a checksum. **Descriptions:** Wikipedia, CC BY-SA 4.0. The app and README credit both
and say that the data was changed.

What a look at the source showed, and what follows:

| Found | So |
|---|---|
| Groups in brackets, such as "(British Empire)", lie over their members | Leave out groups. Use them only to find rulers |
| Only some colonies name their ruler: "British Africa" does, "German Africa" and "Belgian Congo" do not | Complete the rulers by hand |
| Coastlines are rough and miss today's by a little | Cut states at today's coast and give narrow strips left on the coast to the state beside them **(call)** |
| Borders are rough too, and miss today's by up to 15 km where they never changed | Where a border of a state is that close to one of today, draw today's instead. Land narrower than about 17 km between the two goes to the state beside it (added on 2027-01-01) |
| Mexico is missing in 1914, New Zealand in 1914 and 1938, and many small islands | Fill by hand, with an outline from another year of the source or a place's outline of today **(call)** |
| Some links lead elsewhere: "British Africa" goes to "Scramble for Africa" | Correct by hand |
| One state is many records, each for a few years | Its dates run from its first to its last record **(call)** |

- Corrections live in `data/history.toml`, kept by hand like `data/geography.toml`. A correction that
  matches nothing is an error.
- Descriptions are fetched once, kept in the repository with their article and revision, and read through
  before release. Building the maps then needs no Wikipedia. Fetching must be slow and obey Wikipedia's
  limits: it refused bulk requests on 2026-12-26.
- For 1914, 1938 and 1989, every country of today is checked: it has a state, or is on a list of accepted gaps.
  For earlier years, only plain mistakes are corrected, because empty land may be right.
- Borders of early states are estimates. The side pane says so for maps before 1815. **(call)**

## Approaches

1. **A separate file that comes with the app (chosen by the owner).** Each year is a small world of its own,
   read only when chosen, which also suits a later game. Corrections need a release of the app.
2. A further section in the world file. Corrections would arrive monthly, but everybody would download and
   load all maps every time.

Descriptions: Wikipedia's first two sentences (chosen by the owner) over Wikidata's short phrases, which
say little, and texts written by hand, which would all need checking.

Sources: Cliopatria over historical-basemaps, which has only fixed years and wrong names such as "Israel" in
1938, and CShapes, whose licence forbids commercial use and so does not fit the GPL.

## Constraints

- `world.ecu`, its format and the monthly job do not change.
- The new file is installed next to `world.ecu`, is under 7 MB, and is not read while today's map is shown.
  **(call)**
- An old map appears within a second and pans at 60 frames per second. **(call)**
- `atlas-core` stays free of GTK. All interface text goes through `tr` or `trf`.

## Left to the builder

How states are held in memory, as long as hit testing, search, drawing and projections share the code used
for today's places; the layout of the file; where the year sits on the map; the wording of dates.

## Done when

- Tests cover rulers, groups, gaps, corrections, damaged files, and switching between maps and games.
- A check over the real file shows all maps, with a name, dates, link and description for every state.
- The owner has looked at all ten maps in the app.
