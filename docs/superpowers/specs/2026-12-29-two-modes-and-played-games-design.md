# Floating controls, History in Explore, and games played before: design

Date: 2026-12-29. Status: approved 2026-12-29.

Items marked **(call)** were proposed or settled by the builder. The others are the owner's.

## Intent

Looking at today's map and at old maps is one activity, so it gets one mode. A game that was played with settings
of one's own should be one click away the next time. The top bar holds only a few buttons, so the map gets its room.

## Goals

- Two modes, Explore and Learn. Old maps are a switch in Explore.
- The chosen year and what it stands for are always readable on the timeline, and only there.
- The map fills the window, and everything on it looks like one family.
- The games pane offers each combination of settings that was played, once.

## Non-goals

- A log of games, with dates, results or progress over time.
- Changes to the map data, the rules of games, best scores or practice progress.
- Old maps in the progress colours of Learn.
- Other colours for the map, or another font.

## Failure even if it works

- An old map is taken for today's, also during a game.
- The same game is listed twice, or two different games read the same.
- Best scores, practice progress or the last year are lost.

## No top bar

```
┌─────────────────────────────────────────────────┐
│ [🔍] [History ●]  [ Explore | Learn ] [Layers][☰]│
│                      map                        │
│ 1650  After the Thirty Years' War · Borders…    │
│ ──○────○────○────●────○────○────○────○────○──   │
└─────────────────────────────────────────────────┘
```

- The top bar goes away. Its buttons float on the map, which fills the window.
- There is no close button. Ctrl+W and Ctrl+Q close the window as now, and the main menu gets "Quit". **(call)**
- The area around the mode switcher moves the window when dragged, as dragging the map moves the map. **(call)**
- In narrow windows the switcher floats at the bottom, above it the timeline, and History and Layers are icons with
  tooltips. **(call)**
- In a game the question is a pop-up card of its own at the top centre, and stays there while it is asked. "Quit" floats
  at the top left, and lives, score and time at the top right. The map does not change size when a game starts.
  **(call: the places)**
- Flags in questions are larger: 120 px high instead of 64, and 72 px in narrow windows. **(call: the sizes)**

## Look

- Everything that floats has the same solid surface, corner radius and soft shadow: buttons, switcher, timeline,
  legend, progress panel, hover card, game card, result and side pane.
- The timeline has its line behind the dots. GTK rejects its style rule today, as a gradient needs two colours.
- On the timeline the year is large and bold, its note is beside it in normal text, and "Borders are estimates" is
  dimmed.
- When zoomed out, the whole world fits between the controls at the top and at the bottom.
- The side pane, with games or details, is a rounded card over the map and not a column beside it. What is brought
  into view stays clear of it. **(call: the second sentence)**
- Games have smaller rows, the best score on the right, and an icon for their kind: pin, flag or star. A game with
  several kinds has the icon of its first; natural places have one of their own. **(call: the last sentence)**
- The legend in Learn is one bar from yellow to green, from "Practise" to "Known", with "Not asked" beside it. The
  four counts stay.
- The colours of the map, the font, and following the desktop's accent and light or dark style stay as they are.

## History in Explore

- The switch is at the top left of the map, opposite Layers. **(call)**
- Turning it on shows the timeline and the last year viewed, 1914 at first. Turning it off shows today's map. The
  view of the map stays and the details pane closes, as when changing modes now. **(call)**
- It keeps its state when going to Learn and back, and when the app is closed. In Learn it is hidden. **(call)**
- Ctrl+1 is Explore, Ctrl+2 is Learn, and Ctrl+H turns History on or off. Ctrl+3 goes away. **(call)**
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
3. Floating controls and the look.

The app works after each.

## Testing

- Saved choices from before lead to the right mode, switch and year.
- Turning History on and off while a map loads, and going to Learn and back, always ends on the right map.
- The line on the timeline is never empty, also after hovering, stepping with the keyboard and in narrow windows.
- A game on an old map names its year.
- The same settings played twice give one entry, at the top. Choices that mean nothing for a game do not make a
  second one.
- Removing an entry keeps its best score.
- No style rule is rejected by GTK.
- The world is clear of the controls at 1280 × 720 and 360 × 300, and nothing overlaps there, also in a game.
- By hand: every mode in light and dark, wide and narrow, with the keyboard only.

## Left to the builder

How the set and the switch are saved, icons, spacing, animation and exact wording. The README and the app's
description follow the change.
