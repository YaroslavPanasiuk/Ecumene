# Explore, History and Learn: design

Date: 2026-12-27. Status: approved 2026-12-27. The section "Clearer choices" was asked for with the approval; its
wording was not discussed.

Items marked **(call)** were settled while writing this up and not discussed.

## Intent

The app began as a map of today's politics. Historical maps, nature and games came later and were fitted into a
menu, a window called "Advanced" and one long form. The redesign gives each main use a visible place of its own.

What it fixes, found by reading the code and not by watching anyone use the app:

- Fifteen historical maps are a dropdown under Menu → Advanced.
- Everyday controls, such as names and rivers, are in "Advanced", a dialog in front of the map they change.
- Every game starts from a form with up to 19 topic and continent buttons and about eight settings.
- The app remembers what the player knows but shows almost none of it.

The owner has not said which use matters most. That only affects the order of work.

## Goals

- Today's map, old maps and games are each one click away.
- Map options are changed while looking at the map.
- A usual game starts with one click.
- Players see what they know and where to practise.

## Non-goals

- Changes to the map data, its files or the monthly job.
- Changes to the rules of games, best scores or how confidence is counted.
- Animation between years, years in between, due dates, streaks, accounts or syncing.
- A new visual style: it stays a native GNOME app that follows the desktop theme.

## Failure even if it works

- Best scores, practice progress or saved choices are lost.
- An old map is taken for today's.
- A progress colour is taken for a conflict or dispute.
- Something that can be done today can no longer be done.

## Earlier decisions this replaces

| Earlier | Now |
|---|---|
| Historical maps: no timeline | A timeline of the existing years, without animation |
| Historical maps: changing the map closes the side pane | It stays open for the same state in another year |
| Game modes: no ready-made games | A few, next to the full form |
| Practice: no statistics | A progress map, but no charts or history |

## The window

```
┌ 🔍   [ Explore | History | Learn ]       ☰ ┐
│                                  ┌────────┐ │
│                                  │ Layers │ │
│               map                └────────┘ │
│                                             │
│ ▨ conflict  ▨ disputed                      │
│ 1250 BC ──●── 117 ──── 1492 ──── 1989       │  ← History only
└─────────────────────────────────────────────┘
```

- The switcher is in the middle of the top bar. In narrow windows it moves to a bar at the bottom.
- Ctrl+1, Ctrl+2 and Ctrl+3 choose a mode. **(call)**
- The mode is remembered. Switching keeps the view of the map and closes the side pane. **(call)**
- During a game the game bar replaces the top bar and the switcher, as it does now. The Layers button, timeline
  and progress colours are hidden too.
- "Play" leaves the top bar, because Learn replaces it.
- The main menu keeps Game Sounds, Reset Practice Progress, the two update items and About.

## Explore

Today's map, with search, hover and the details pane as they are.

The **Layers** button opens a popover on the map. Every change shows at once.

| Section | Explore | History |
|---|---|---|
| Map | Projection | Projection, Today's Borders |
| Political | Countries (which list), Borders, Names, Disputed Areas, Conflict Areas | Borders, Names |
| Geography | Seas, Lakes, Rivers, Mountains, Famous Places | the same |

- It replaces the Advanced window and the Projection submenu, and uses the same settings.
- Controls that mean nothing in a mode are left out, not greyed out. **(call)**
- It scrolls if the window is too low for it. **(call)**

## Clearer choices

The owner asked for these three on 2026-12-27.

**What a year stands for.** Wherever a year is chosen, a short note says why it matters: **(call: the wording)**

| Year | Note |
|---|---|
| 1250 BC | Bronze Age empires, before their collapse |
| 500 BC | Before the wars between Persia and Greece |
| 323 BC | The death of Alexander the Great |
| AD 117 | The Roman Empire at its largest |
| AD 565 | The death of Justinian, before the rise of Islam |
| AD 800 | Charlemagne is crowned emperor |
| 1279 | The Mongols complete their conquest of China |
| 1492 | Columbus reaches the Americas |
| 1650 | After the Thirty Years' War |
| 1783 | The United States wins its independence |
| 1815 | After the defeat of Napoleon |
| 1880 | Before the Scramble for Africa |
| 1914 | Before the First World War |
| 1938 | Before the Second World War |
| 1989 | Before the collapse of the Soviet Union |

- In lists the note is under the year, for every year before one is chosen. On the timeline it shows on hover and
  keyboard focus, before the map changes, and next to the chosen year.
- It is also under the year on the map, but not during a game, where it could give an answer away. **(call)**

**No choice is cut off.** "UN Members and Observers" is cut off now, even in the open list. Every selector shows
its texts in full, and wraps them where there is no room.

**The number of questions says so.** The row "Questions" in the game form becomes "Number of Questions", and the
field below it, for a number of one's own, "Custom Number". "Which Questions" keeps its name, as it chooses the
kind. **(call)**

## History

- The timeline has 15 evenly spaced stops, each with its year. The gaps are not to scale, so every stop must be
  readable as a year.
- In narrow windows only the first, last and chosen years have labels, with buttons for the previous and next
  year. **(call)**
- Left and Right step through the years while the timeline has the focus. On the map they still move the map.
  **(call)**
- While somebody steps quickly, only the last chosen year has to appear. A year takes about 0.2 s today.
- The year stays visible on the map. Before 1815 it also says "Borders are estimates", which only the details
  pane says now. The badge has the note from "Clearer choices" too.
- If a state is selected and the next year has one with the same name and the same Wikipedia article, it stays
  selected. Otherwise the pane closes. A shared name alone is not enough. **(call)**
- The first visit shows 1914; later ones show the last year. **(call)**
- If the file with old maps is missing, History cannot be chosen. If one map cannot be opened, the app says so
  and returns to Explore. **(call)**

## Learn

Today's map in progress colours, with the games in the side pane.

```
┌───────────────────────────────┬───────────────────────┐
│                               │ Practise Mistakes  12 │
│                               │ Play Last Game Again  │
│   map in progress colours     │ ───────────────────── │
│                               │ Countries of Europe   │
│                               │ Countries of World    │
│                               │ Flags                 │
│ ░ not asked  ▒ practise       │ Capitals              │
│ ▓ learning   █ known          │ ───────────────────── │
│ [ Location | Flag | Capital ] │ Custom Game…          │
└───────────────────────────────┴───────────────────────┘
```

In narrow windows the pane covers the map. Closing it shows the map with a "Games" button to open it again.
**(call)**

**Ready-made games**

- *Practise Mistakes* asks every open mistake on today's map, about countries and nature. The number is the
  number of questions. It is hidden when there are none. Mistakes on old maps are practised through Custom Game.
  **(call)**
- *Play Last Game Again* starts a new game with the same choices. It does not resume one that was quit. (In
  conversation this was called "Continue last game".) It is hidden until a game has been played.
- The other four use today's default rules: ISO list, all questions in random order, no time limit, one life,
  finished places turn gray. They therefore share the best scores that such games already have. **(call)**
- Each shows its best score, if there is one. **(call)**
- All but Practise Mistakes count as the last game. **(call)**

**Custom Game** opens today's form with everything it can do. Time, lives, number of questions and graying out
are folded under "Rules". The folded row sums up what differs from the defaults, such as "3 lives · 10 seconds",
so that no rule is a surprise. **(call)**

After a game, Close returns to the mode, year and view from before.

**Progress colours**

- They show one topic at a time: Location, Flag or Capital.
- There are four steps, from the confidence the app already keeps: **(call: the limits)**

| Step | Confidence | For example |
|---|---|---|
| Not asked | no answer yet | |
| Practise | below 0.4 | the last answer was a mistake |
| Learning | 0.4 to below 0.75 | one or two right answers |
| Known | 0.75 and more | three right answers and no mistakes |

- One hue, blue or green, from pale to strong in the light style and the reverse in the dark one. "Not asked"
  has no hue. Red and hatching are never used. A legend names the steps.
- Hovering names the country and its step, so colour is never the only sign. **(call)**
- A country without a question on the topic, such as one without a flag of its own, looks like "Not asked" and
  says "No question" on hover. **(call)**
- Disputes and conflicts are hidden. Layers and search are not offered. **(call)**
- Clicking a country opens a small popover with its name, its step and a button such as "Play Europe". A country
  in two continents gets two buttons. The game asks the topic that is shown. In conversation a click started the
  game at once; the extra step keeps a stray click from doing that. **(call)**
- Natural places have no progress colours in this version. **(call)**

## Approaches

| Approach | Trade-off |
|---|---|
| **Three modes (picked)** | Each use is visible; the switcher takes permanent space and the most work |
| Same window, better menus: a Layers button and a year dropdown in the top bar | Least work, but games and progress stay hidden behind a dialog |
| A start page with cards for map, history and games | Room to explain things, but a step before the map on every start |

## Constraints

- Every existing setting, best score and `practice.json` keep their names and meaning. The mode is a new setting.
- Somebody whose saved map is an old year starts in History with that year. Others start in Explore.
- The remembered year then means "the last year in History" and no longer decides alone which map is shown.
- The progress colours use the per-country colours that games already use, so the drawing code should not need
  new kinds of shapes.
- `atlas-core` stays free of GTK. All text goes through `tr` or `trf`.
- It needs nothing newer than libadwaita 1.7, as now.
- It works by keyboard and screen reader, in light and dark, and at the smallest window size, 360 × 300.
- The map still pans at 60 frames per second and uses no CPU while idle.

## Order of work

Each step is usable by itself and gets its own plan.

1. **Clearer choices and Layers:** the three changes above; then the popover replaces the Advanced window and the Projection submenu. Until step 2 it also has the
   choice of year.
2. **Modes and timeline:** the switcher with Explore and History. "Play" stays until step 3.
3. **Learn:** the ready-made games and the folded form. "Play" goes away.
4. **Progress map:** the colours, legend and popover.

If playing matters more than the atlas, step 3 can come first, opened by the Play button until step 2 adds the
switcher.

## Testing

- Settings: old ones lead to the right mode and year; best scores and progress are unchanged.
- Modes: switching while a map loads, while new data arrives and right after a game always ends on the right map.
- History: quick stepping, a state that continues, one that only shares a name, and a damaged file.
- Learn: each number shown is the number of questions asked, and the ready-made games find existing best scores.
- Progress: the limits between steps, and "Not asked" against "answered wrongly", which both have confidence 0.
- By hand: every mode in light and dark, wide and narrow, with the keyboard only.

## Left to the builder

Icons, exact colours, spacing, animation, wording, and how the timeline and switcher are built.
