# A layer of subdivisions: design

Date: 2027-01-01. Status: approved 2027-01-01.

The owner approved the approach and the behaviour below. Items marked **(call)** were settled while writing this up
and not discussed.

## Intent

The second of the three projects in `2026-12-28-subdivision-data-design.md`: explore the first-level subdivisions of
countries on today's map. It also lays the groundwork for the quiz, which gets a design of its own.

## Goals

- A switch "Subdivisions" under Political in the Layers popover, off by default. It needs Country Borders.
- Borders between units, thinner and lighter than those of countries, once a country is large enough on the screen.
  Countries keep their colours.
- Names of units where they fit. They give way to names of countries.
- A hover card with the unit's name, type and country, and its capital and population if known.
- A click on a visible unit selects it. The side pane has its type, local name, capital, population, area and
  neighbours, and a link to the country.
- Data that is not fully checked says so, with its date.

## Non-goals

- Search, flags, the quiz, and a choice of colours by unit.
- Changes to the data. Findings are worked through separately.
- Subdivisions in Learn, in games and in History.

## Failure even if it works

- Panning stutters, or memory grows with every country that was visited.
- A country can no longer be reached because its units always take the click.
- Unchecked or outdated units look like checked ones.

## Behaviour

- Units are shown per country, by the size of its largest part on the screen, not at one zoom for all. The threshold
  is set by looking at it. **(call)**
- Where units are not visible, hovering and clicking work on the country as they do now.
- Disputes and conflicts stay on top and win a click. Small places that are dots also stay as they are.
- Only the countries of the list in use are places on the map. Where a territory joins its country, its units are not
  shown unless the country's own data has them. **(call)**
- Places in the state `None` have no units, and look and work as they do now.
- Turning the layer, borders or today's map off clears a selected unit. **(call)**
- Every projection works, also for the capital of a unit.
- The note in the pane is "Not fully checked" with the date of the data. For the Central African Republic and the
  Republic of the Congo it says that the units are outdated.
- A file that is missing or damaged logs a warning, and the map works without the layer. **(call)**

## Constraints

- Nothing is read while the switch is off. Starting the app does not get slower.
- Countries are decoded and prepared on another thread, and the number kept is limited, so memory has a bound.
- Frame times stay within the target in `docs/performance.md`; this is measured with the layer on.
- The app shows the credit to OpenStreetMap and its licence in About, and the Nix package installs the file.
- New text can be translated. Names of units come from the data.

## Approaches

| Approach | Trade-off |
|---|---|
| **Every country in view, when it is large enough (picked)** | Browsing goes across borders and the world view stays clean; loading needs care |
| Only the selected country | Simpler and lighter, but neighbours cannot be compared, and it takes another click |

Loading all units at once was ruled out: memory is already slightly over its target.

## Left to the builder

The threshold, how many countries are kept, the line width and colour, and how meshes are split on the graphics card.
