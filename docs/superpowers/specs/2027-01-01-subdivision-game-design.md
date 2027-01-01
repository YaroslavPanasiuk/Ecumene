# A game about subdivisions: design

Date: 2027-01-01. Status: approved 2027-01-01.

The owner decided the scope, which countries take part, and the approach. Items marked **(call)** were proposed or
settled by the builder.

## Intent

The third of the three projects in `2026-12-28-subdivision-data-design.md`: be quizzed on the first-level
subdivisions of countries. The player reads a name and clicks the subdivision. The builder takes the purpose to be
learning them, as with countries now.

## Goals

- Play the subdivisions of one country, of any continents, or of the whole world.
- Every country that has subdivisions in the data takes part, except the two whose units are known to be outdated
  (`OUTDATED`: the Central African Republic and the Republic of the Congo). That leaves 173 countries.
- The rules of other games work here too: lives, time, number of questions, repeated mistakes, graying out, Weak
  Spots First, My Mistakes, best scores and Played Before.
- Countries that are not fully checked say so before the game starts.

This replaces the rule of the data design that only checked countries can be in the quiz.

## Non-goals

- Questions about capitals, flags or local names of subdivisions.
- One game that mixes subdivisions with countries, flags, capitals or nature.
- Several single countries in one game. **(call)**
- Progress colours for subdivisions on the map of Learn, and starting this game by clicking a country there. **(call)**
- Changes to what the data says. The file may be arranged differently, or hold more that is derived from the same
  data, such as the keys for the menu or the outlines of quiz sets.

## Failure even if it works

- A click on a country whose units are not shown yet costs a life.
- The player cannot tell which of two units with the same name is meant.
- Explore, or starting the app, gets slower for people who never play this.
- Existing best scores, games played before or practice progress are lost or change their meaning.

## The menu

Custom Game begins with a choice of what the game is about. **(call)** With Subdivisions, everything that means
nothing there is hidden and keeps its value: the map's year, topics, nature and the list of countries.

```
┌ Custom Game ─────────────────────────────┐
│  [ Countries and Nature | Subdivisions ] │
│  Where                                   │
│  ( World ) ( Africa ) ( Asia ) ( Europe )│
│  ( North America ) …   ( One Country )   │
│  Country        Japan                  ▾ │
│                 Not fully checked        │
│  Game                                    │
│  Which Questions   Random              ▾ │
│  Rules             Usual rules         ▾ │
│  47 questions · Best: 31        [ Play ] │
└──────────────────────────────────────────┘
```

- **One Country** excludes World and the continents, and the other way round. It shows the row Country: a list that
  can be searched, in the order of the alphabet, with the number of subdivisions of each.
- A country counts for every continent that the app has it in, with all of its units, as in the other games. So all
  of Russia is in Europe and in Asia. **(call)**
- Continents without subdivisions, which is only Antarctica, are not offered. **(call)**
- The list of countries in use does not matter. Every place with units of its own takes part, such as Kosovo,
  Taiwan and Greenland. **(call)**
- "Not fully checked" stands below a country that is not. For continents and the world, a line says how many of the
  countries are not fully checked. Rows of Played Before say the same, as they start a game without the menu.
  **(call: the wording, and Played Before)**
- If all of more than 200 questions would be asked, the menu offers "Ask only 50" beside the number. Nothing is
  limited unless the player says so. **(call)**
- If the file of subdivisions is missing or damaged, the choice Subdivisions cannot be used, and the rest of the menu
  works. **(call)**

## The game

- **The question** is the name. With more than one country in the game it also names the country: "Eastern", and
  below it "Ghana". About 40 names are in more than one country. Only units of that country are right. **(call)**
- **The map** has the chosen units as places, each in its palette colour. All other land is plain, without names,
  borders or clicks. Borders between countries are stronger than those between units. No names are shown on the map
  while a question is open, as in other games.
- **Countries that are small on the screen:** in a game with several countries, one that is smaller than the size at
  which Explore shows units is a single shape in one colour, without units, their borders or dots. A click on it
  flies to it. That is neither right nor a mistake, whatever is asked, and the clock goes on. **(call: the size)**
- **Countries that are large enough** show their units and follow the usual rules for clicks. Small units in them
  have the same tolerance as small countries in other games, and the player can zoom in. A game about one country
  always shows its units. **(call)**
- **The view** at the start fits the continents or the world as in other games. A single country, also when a click
  flies to it, is fitted with all of its units and not only its largest island. Units so far away that the rest would
  become small, such as Alaska and Hawaii, are left out of the view, and the player moves the map to reach them. A
  flight always has the clicked place in view. **(call)**
- **A mistake** names both units, with their countries if they differ, and brings the answer into view.
- **Which questions come:** with a limit, a plain draw would mostly ask about countries with many units. So countries
  take turns in a random order, each giving one unit per turn until it has none left, and then the questions are
  shuffled. With Weak Spots First, a country's weaker units tend to be drawn first. Without a limit, or for one
  country, the order is as in other games. **(call)**
- **Reminders:** `2027-01-01-country-reminders-design.md` is built first, as both change the explanation of mistakes.
  After a right guess its card shows the subdivision, its country, and its capital if known. The explanation of a
  mistake names the capitals too. The owner approved this.
- **Slovenia** is asked by its 12 statistical regions, its quiz set, not its 212 municipalities. Whenever a country
  has a quiz set, the game uses it. Borders inside a region are not drawn.
- Leaving the game brings back the map, the view and the selection from before.

## What is kept

- Progress is kept for each unit by its key, such as `UA-43`, in the same file as now. Regions of a quiz set have
  no code, so they are kept by their country and name. **(call)**
- Each scope and set of rules has its own best score. Keys of existing scores stay as they are.
- Played Before describes these games like "Subdivisions · Japan" or "Subdivisions · Europe · 3 lives". They get an
  icon of their own. **(call)**
- Practise Mistakes in the games pane stays about countries and nature, because one game has one map. Mistakes about
  subdivisions are practised with My Mistakes in Custom Game. **(call)**
- Saved games from before read as games about countries and nature.

## Constraints

- No units are read, and the app starts no slower, unless the menu or such a game needs them. The menu opens without
  a noticeable wait, and can still count questions, mistakes included.
- Only the chosen countries are decoded, off the main thread. What a game loaded is let go when it ends.
- The world has about 3,420 units. It is the worst case and is measured first, before the rest is built on it:
  frames take no longer than with today's map in the same session, and the map of the game appears within 1 s after
  Play. If it does not, the owner is asked before anything is left out. **(call)**
- Every projection works. New text can be translated; names of units come from the data.
- The working tree had changes that were not committed when this was written, also in the menu and the game window.
  They are the owner's and must stay.

## Approaches

| Approach | Trade-off |
|---|---|
| **A map of its own, made of subdivisions (picked)** | Works like games on old maps, so colours, clicks, mistakes and projections are reused; no mixing with other topics, and a short load |
| A third kind of thing on today's map | Could mix topics; filling, marking and tolerant clicks would be written anew, and loading by view does not suit a game |
| One country after another | Lightest; the player never has to find the country, so it is another, easier game |

## Left to the builder

How the game's map is represented and told apart from today's and old ones, how the setup stores the scope, where the
menu gets its counts from, the widget of the country list, and line widths.
