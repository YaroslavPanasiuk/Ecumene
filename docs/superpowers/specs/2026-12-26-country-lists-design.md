# Country lists: design

Date: 2026-12-26. Status: approved 2026-12-26.

## Why

The map always shows every place, down to reefs and military bases. People should be able to choose which
list of countries it follows, so that it matches the usual idea of a country.

## What

Advanced → Political gets a choice, "Countries":

| Choice | Places |
|---|---|
| ISO country codes (default) | the 249 places with a code in ISO 3166-1 |
| UN members | 193 states |
| UN members and observers | also Palestine and Vatican City |
| All states | also Kosovo, Taiwan and Western Sahara (8 places until 2026-12-28) |
| Everything | every place in the data, as before |

- A place that is not on the list but belongs to one that is **joins** it: same colour, no border or name of
  its own; hovering and clicking give the owner.
- Any other place becomes **plain land**: grey, without a name, not a place to hover, click or search for.
- Disputed and conflict areas keep their own switches, also over plain land. A dispute about a whole place
  that is not on the list is then an area of its own. **(call)**
- Without country borders, plain land has the colour of all other land. **(call)**
- Search finds only places on the list, besides disputes and natural places.
- The game asks only about places on the list. Each list has its own best scores; those from before belong to
  "Everything". In a game plain land looks like places that take no part. **(call)**
- Maps of earlier years do not change, and the choice is greyed out there.
- The choice is remembered.

Not included: lists that people make themselves, and new map data. Cook Islands and Niue stay territories of
New Zealand.

## Approaches

1. **Filter the world when it is loaded (chosen).** One function turns the world into one with fewer places.
   Drawing, hit testing, search and the game need to know nearly nothing about lists. Changing the list
   loads the world again, as changing the projection does.
2. **Hide places while drawing.** Changes at once, but every part of the app has to ask whether a place is
   shown, and borders inside joined land cannot be removed.
3. **A world file per list.** Needs new data and an update of the monthly job for something the app can work out.
