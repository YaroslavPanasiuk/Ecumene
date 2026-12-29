# History in Explore, and games played before: design

Date: 2026-12-29. Status: waiting for approval.

Items marked **(call)** were proposed or settled by the builder. The others are the owner's.

## Intent

Looking at today's map and at old maps is one activity, so it gets one mode. A game that was played with settings
of one's own should be one click away the next time.

## Goals

- Two modes, Explore and Learn. Old maps are a switch in Explore.
- The chosen year and what it stands for are always readable on the timeline, and only there.
- The games pane offers each combination of settings that was played, once.

## Non-goals

- A log of games, with dates, results or progress over time.
- Changes to the map data, the rules of games, best scores or practice progress.
- Old maps in the progress colours of Learn.

## Failure even if it works

- An old map is taken for today's, also during a game.
- The same game is listed twice, or two different games read the same.
- Best scores, practice progress or the last year are lost.

## History in Explore

```
┌ 🔍          [ Explore | Learn ]               ☰ ┐
│ [History ●]                          [ Layers ] │
│                      map                        │
│ 1650 · After the Thirty Years' War · Borders…   │
│ ──○────○────○────●────○────○────○────○────○──   │
└─────────────────────────────────────────────────┘
```

- The switch is at the top left of the map, opposite Layers. **(call)**
- Turning it on shows the timeline and the last year viewed, 1914 at first. Turning it off shows today's map. The
  view of the map stays and the details pane closes, as when changing modes now. **(call)**
- It keeps its state when going to Learn and back, and when the app is closed. In Learn it is hidden. **(call)**
- Ctrl+1 is Explore, Ctrl+2 is Learn, and Ctrl+H turns History on or off. **(call)**
- Without the file of old maps the switch cannot be used. If one map cannot be opened, the app says so and turns
  the switch off. **(call)**
- The label at the top of the map goes away. The line on the timeline always shows the year and its note, and
  before 1815 also "Borders are estimates". It wraps in narrow windows.
- Pointing at another year shows that year in the same line, and leaving it shows the chosen one again. The chosen
  stop stays marked meanwhile. **(call)**
- A game on an old map has no timeline, so there a small label at the top still names the year, with "Borders are
  estimates" where that is true, but without the note, which could give an answer away. **(call)**

## Games pane

```
Practise Mistakes                  12 questions
───────────────────────────────────────────────
Countries of the World             Best: 87
Flags                              Best: 38
Capitals
───────────────────────────────────────────────
Played Before
Flag · Europe · 3 lives            Best: 31  ✎ ✕
Location · 1914 · 10 seconds       Best: 22  ✎ ✕
Show All (9)
───────────────────────────────────────────────
Custom Game…
```

- "Countries of Europe" goes away. The game can still be played through Custom Game or by clicking a country of
  Europe on the map in Learn, and its best score stays.
- "Played Before" replaces "Play Last Game Again". **(call)**
- It is a set. Two games are the same if they share a best score, so `Catalog::key` decides. Playing one again
  moves it to the top.
- The five newest are shown, and "Show All" unfolds the rest. The set has no limit. **(call: five, no limit)**
- A click starts the game. ✎ opens Custom Game with its settings filled in. ✕ removes it from the set and keeps
  its best score. **(call)**
- A game joins when it starts, also if it is left early. **(call)**
- World, Flags, Capitals and Practise Mistakes with their usual settings never join, as they are always in the
  pane. **(call)**
- An entry names everything that makes it different, also the country list if it is not the usual one, and that all
  natural places are asked and not only famous ones. **(call)**
- An entry that has no questions now is hidden, not removed: its mistakes may all be learnt, or its map missing.
  **(call)**
- The heading is hidden while there is nothing below it. **(call)**

## Saved choices

- Somebody whose saved mode is History, or who has a saved year and no mode, starts in Explore with History on.
- The set begins with the last game, unless that is one of the games that never join.
- The other settings, best scores and `practice.json` keep their names and meaning.
- An entry that cannot be read is skipped, and the others stay.

## Approaches

| Approach | Trade-off |
|---|---|
| **The set in the games pane (picked)** | One click to play again; the pane gets longer |
| The set on a page of its own | A short pane, but one more click for every game |

## Constraints

- `atlas-core` stays free of GTK. All text goes through `tr` or `trf`.
- It needs nothing newer than libadwaita 1.7.
- It works by keyboard and screen reader, in light and dark, and at 360 × 300.

## Order of work

1. History in Explore.
2. The games pane.

Each works without the other.

## Testing

- Saved choices from before lead to the right mode, switch and year.
- Turning History on and off while a map loads, and going to Learn and back, always ends on the right map.
- The line on the timeline is never empty, also after hovering, stepping with the keyboard and in narrow windows.
- A game on an old map names its year.
- The same settings played twice give one entry, at the top. Choices that mean nothing for a game do not make a
  second one.
- Removing an entry keeps its best score.

## Left to the builder

How the set and the switch are saved, icons, spacing, animation and exact wording. The README and the app's
description follow the change.
