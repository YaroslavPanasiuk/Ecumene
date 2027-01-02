# Custom Game in three tabs

The owner asked for Countries, Subdivisions and Nature as separate tabs of Custom Game, and approved this design on
2 January 2027. It replaces the choice between "Countries and Nature" and "Subdivisions" in
`2027-01-01-subdivision-game-design.md`.

```
[ Countries | Subdivisions | Nature ]

Countries:     Map (year) · Location/Flag/Capital · Count as Countries · Where
Subdivisions:  as before
Nature:        Seas, Bays, Rivers… · Which Ones (Famous/All) · Where
```

- A new game is about one tab only. Ticks in the others are kept, also for the next menu, and do not count.
- "Where" and "Game" are shared by all tabs. Old maps without continents hide "Where" only under Countries.
- Nature always uses today's map. With nothing ticked there, the menu says "Choose what to guess".
- The menu begins with the tab of the last game.
- Games that mix countries and nature stay in Played Before with their best scores and can be started. Editing one
  opens Countries, with its natural places ticked under Nature.
- Practise Mistakes in the games pane still covers both.

## Approaches

- **Each tab is a game of its own (chosen).** What is counted is what can be seen.
- **Tabs that add up to one mixed game.** Mixed games would stay possible, but hidden ticks would change the game.

What was ticked in all tabs, and the year, are saved apart from the last game (`menu-topics`, `menu-year`), so that
the last game holds only what it asked.
