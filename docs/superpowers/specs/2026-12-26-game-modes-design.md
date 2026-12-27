# Game modes: design

Date: 2026-12-26. Status: approved 2026-12-26.

Extends the [find-the-place game](2026-12-26-find-places-game-design.md), whose rules hold unless this says
otherwise. Items marked **(call)** were settled while writing this up and not discussed.

## Intent

One menu to set up any game quickly: what to guess, where, what counts as a country, and how many questions.
Topics can be mixed freely, such as flags, capitals and locations in Africa, or only the lakes of North
America. Every combination has its own best score.

## Goals

- Games about the location, flag and capital of countries, and about nine groups of natural places.
- The same for the states of earlier years, as a special case with fewer choices.
- Everything on one page, starting from the last game's choices.

## Non-goals

- Picking a flag from several, clicking the spot of a city, typing answers.
- Timer, hints, lives, online scores, a page listing all records, ready-made games.
- Mixing an old map with nature or with today's countries, or several years in one game.
- Flags and capitals of old states outside the game.

## Failure even if it works

- Setting up a simple game takes longer than today.
- A game ends through a click the player reasonably thinks was right.
- Something on the screen gives the answer away.
- Records of today's game are lost.

## Approaches

| Approach | Trade-off |
|---|---|
| **One game with a mixed pile of questions (picked)** | Combinations and records follow naturally; the rules must handle several kinds of things |
| A separate game per topic | Simpler parts, but topics could hardly be mixed |

| Menu | Trade-off |
|---|---|
| **One page (picked)** | Everything is visible and quick to change; the page is fuller |
| Step by step | Simpler pages, but slower |
| One page with ready-made games | More to maintain and to look at |

## The menu

```
┌─────────────────── Play ─────────────────── ✕ ┐
│ Map         [Today ▾]                         │
│                                               │
│ Countries   [✓ Location] [✓ Flag] [✓ Capital] │
│             Count as countries [ISO codes ▾]  │
│                                               │
│ Nature      [Seas] [Bays] [Straits] [Lakes]   │
│             [Rivers] [Peaks] [Ranges]         │
│             [Deserts] [Famous Places]         │
│             (•) Famous  ( ) All               │
│                                               │
│ Where       [World] [✓ Africa] [Asia] …       │
│                                               │
│ Questions   [All ▾]                           │
│ Gray out guessed places                  (●)  │
│                                               │
│ 170 questions · Best: 42          [  Start  ] │
└───────────────────────────────────────────────┘
```

The owner approved a picture of the menu on 2026-12-26: Map, Countries, Nature, Where and Game from top to
bottom, the count and Start in a bar that is always visible. It needs GNOME 48 (libadwaita 1.7). On old maps the
heading "Countries" reads "States", and Famous or All is a row "Which Ones".

- **Map:** Today, or one of the ten years.
- **Count as countries:** the five lists of Advanced → Political. The game keeps its own choice, separate
  from the map's. It is shown only if a country topic is ticked. **(call)**
- **Famous / All:** shown only if a natural group is ticked. Famous means ranks 0 to 3.
- **Where:** World ticks all seven continents; unticking one unticks World.
- **Questions:** All, 10, 20, 50, 100 or Custom, which opens a field for a number. **(call: the numbers)**
  A number above what is available means all of them.
- **Gray out guessed places:** on at first, as the game is now. Turning it off makes the game harder; see
  below. It is there for every map and topic, including nature.
- The last line always shows how many questions the game will have, before it starts, and the best score. It
  changes with every choice: "170 questions", or with a limit "50 of 170 questions". If the limit is above
  what is available, it shows the real number. It is exactly the total that the game then counts to.
- Start needs at least one question. If there are none, the last line says what to tick. **(call)**
- Every choice is remembered. The first time it is Today, Location, ISO codes, World and All, so that Start
  works at once; somebody who has played keeps their continents. **(call)**
- With an old map, "Count as countries" and Nature are hidden, and Where appears only for 1815, 1914 and
  1938. Flag appears only for those years as well. Hidden choices come back with Today. **(call)**

## Questions

| Topic | The bar shows | Right answer |
|---|---|---|
| Location | Find: Kenya | the country |
| Flag | the flag, large enough to tell details | the country |
| Capital | Capital: Nairobi | the country |
| Nature | Find the river: Danube | the river |

- All questions are shuffled together. A limit draws that many at random from all of them.
- The same country is not asked twice in a row if that can be avoided. **(call)**
- Whatever has no flag or no capital gets no such question. Neither does a territory for its flag if that is
  the flag of the state it belongs to.
- If a question fits several things in the game, each of them is right: two rivers or capitals with the same
  name, or flags that are nearly the same, as those of Chad and Romania, or Indonesia and Monaco. Such flags
  are listed by hand. **(call)**

### Natural groups

| Group | Kinds | Famous | All |
|---|---|---|---|
| Seas | oceans, seas | 50 | 69 |
| Bays | bays, gulfs | 18 | 90 |
| Straits | straits | 6 | 33 |
| Lakes | lakes, reservoirs | 82 | 324 |
| Rivers | rivers | 77 | 341 |
| Peaks | peaks | 50 | 276 |
| Ranges | mountain ranges | 75 | 219 |
| Deserts | deserts | 17 | 57 |
| Famous Places | canyons, waterfalls, capes, islands, sights | 32 | 51 |

Lakes without a name are never asked. A river, lake or other place on land belongs to every continent it lies
in, a sea, bay or strait to every continent it touches.

## What a click means

The order of rules stays: the answer within reach is right; something finished is ignored; anything else that
could be the answer ends the game; the rest is ignored. New is:

- Only things of the group being asked count. If a river is asked, clicking a country does nothing. The three
  country topics are one group.
- With a limit, everything in the chosen area still counts, not only what was drawn. Otherwise the map would
  show which countries come up. **(call)**
- **Seas inside seas:** the source's Mediterranean leaves out the Adriatic, and its oceans leave out their
  seas. A click on a part is right for the whole, but not the other way round. Which is part of which is kept
  by hand in `data/geography.toml`. **(call)**
- Ranges and deserts overlap. All of those under the pointer are within reach, so the Libyan Desert is also
  right for the Sahara. If none is the answer, the smallest one was clicked. **(call)**
- Rivers, markers and small areas can be hit from 14 pixels away, like tiny countries. **(call)**

### Without graying out

- Guessed places keep their normal look and still react to the pointer. A right answer only flashes briefly.
- Clicking a guessed place when something else is asked is a mistake and ends the game, as nothing shows that
  it is done. **(call)**
- The second click of a double-click is still never a mistake.

## What the map shows during a game

- Unless graying out is off, a country or place turns gray once all of its drawn questions are answered. Before that, a right answer
  flashes briefly, so that the player knows it counted. **(call)**
- Lakes and rivers that take part are drawn all the time. Peaks, ranges, deserts, straits, bays and famous
  places are drawn only while their group is asked. No names are shown. **(call)**
- What the pointer is on gets an outline, if its group is asked.
- In a game only about nature, countries are pale with faint borders and do not react. **(call)**
- The flag is described to screen readers only as "flag". **(call)**
- After a mistake, the panel names what was clicked and what was right, as now. "Change continents" becomes
  "Change game". "Play again" draws new questions.

## Old maps

- A game asks about the states of one year, including colonies that the map shows as states of their own.
- **Capitals** for all ten years and **flags** for 1815, 1914 and 1938, where a verified one is known.
- Wikidata, looked up on 2026-12-26, has this to start from. Counts will fall after checking:

| Year | States | Flag | Capital with position |
|---|---|---|---|
| 1250 BC | 8 | – | 6 |
| 500 BC | 44 | – | 31 |
| 323 BC | 36 | – | 22 |
| 117 | 36 | – | 16 |
| 800 | 76 | – | 48 |
| 1279 | 121 | – | 82 |
| 1492 | 128 | – | 101 |
| 1815 | 139 | 100 | 106 |
| 1914 | 84 | 79 | 79 |
| 1938 | 95 | 91 | 89 |

- Each flag and capital must be the one in use in the year of the map. Many states list several capitals. They
  are checked against Wikipedia and kept by hand in the repository. Unclear ones are left out.
- A state is in every continent where at least a twentieth of its land lies, with corrections by hand.
  **(call)**
- After the game the map returns to what it was before.

## Records

- A record belongs to: map, topics, country list, natural groups, Famous or All, continents, limit, and
  whether guessed places turn gray. Parts
  that do not matter are left out: the country list in a game about lakes, for example.
- A limit that covers all questions is the same game as All. **(call)**
- Order of ticking does not matter. World is the same as all seven continents.
- A game of locations of today's countries without a limit and with graying out keeps the key it has now, so records stay.

## Data

- **Outlines** of seas, bays, straits, ranges and deserts come from the Natural Earth files that are already
  used; only their names are kept today.
- Outlines, continents and "part of" go into a new section at the end of `world.ecu`. Older apps ignore it.
  If downloaded data lacks it, it is filled in from the file that came with the app, as was done for capitals.
- Flags and capitals of old states go into `history.ecu`, which is only ever read by the app it came with.
  It stays under 5 MB if possible. Flags that ask for attribution are listed like today's.

## Constraints

- `atlas-core` stays free of GTK. All text goes through `tr` or `trf`.
- Works in all eight projections, light and dark, and in narrow windows.
- The map still pans at 60 frames per second with all groups in play.
- `data/last-run.json` and the monthly job keep working.

## Order of work

Each step is usable by itself and gets its own plan.

1. The new menu with locations, flags and capitals of today, country list, limit and records.
2. Nature: outlines, continents, parts, and the nine groups.
3. Old maps: locations first, then capitals and flags as they are checked.

A choice appears in the menu only once it works.

## Testing

- Rules: each click rule for each group, parts and wholes, overlaps, things with the same name or flag,
  finished places with and without graying out, limits, and no immediate repeats.
- Menu: the number of questions shown is the number asked, for every topic, area and limit.
- Records: old keys are unchanged, different games never share one, and equal games always do.
- Data: every named feature has a continent, "part of" has no circles, every outline is sound in every
  projection, and each old flag and capital belongs to a state on that map.
- By hand in the running app: a won, lost and quit game for each step, and exploring afterwards.

## Left to the builder

Colours, wording, animation, how the choices wrap in narrow windows, and how questions are held in memory.
