# Data about first-level subdivisions: design

Date: 2026-12-28. Status: approved 2026-12-28.

The owner approved the approach, OpenStreetMap as the main source and its licence for the new file. Items marked
**(call)** were settled while writing this up and not discussed.

## Intent

The owner wants to explore the subdivisions of countries and be quizzed on them, and asked for reliable data for
all first-level subdivisions of all countries. This design is only about that data.

It is the first of three projects. The other two get designs of their own:

1. **The data (this one).**
2. **The layer:** a switch "Subdivisions" under Layers, with names, hover and details.
3. **The quiz:** an entry under Learn, where one country is chosen and its subdivisions are found by name.

There is no fourth mode, and History does not show subdivisions.

## Goals

- Every first-level subdivision of every country, as of a stated date, with a border and an English name.
- Type, capital, population and area where they are known.
- Every departure from the sources is written down with its reason and evidence.
- It is known for each country whether its data passed the checks.

## Non-goals

- Second-level subdivisions, subdivisions of earlier years, and their flags.
- Anything that the app shows. Projects 2 and 3 decide that.
- Changes to `world.ecu`, today's borders, disputes or conflicts.

## Failure even if it works

- A subdivision contradicts the country borders of the app, such as Crimea in Russia.
- A list is complete but out of date, and nobody is told.
- Data that failed a check looks like data that passed.

## What was measured

On 2026-12-28, against Debian's copy of ISO 3166-2, which has 3,590 top-level codes in 200 countries and
territories. Only codes and counts were compared, not borders.

| Source | Result |
|---|---|
| OpenStreetMap, relations with a boundary and an ISO 3166-2 code | 3,563 of the codes; all of them in 191 of 200 countries |
| geoBoundaries, gbOpen ADM1 | the same number of areas in 147 countries; mostly from 2015 or later; the licence differs by country |
| Natural Earth, master branch | the same codes in 88 countries |
| Wikidata | all but 76 of the codes |

The 27 codes that OpenStreetMap lacks show that **the ISO list cannot be trusted alone**:

| Missing | Likely reason, to be confirmed |
|---|---|
| Indonesia 7, Cape Verde 2 | Groups of islands, not units of government |
| Norway 3, Latvia 1, Vietnam 1 | Units that were merged or split since. The list is behind |
| Netherlands 3, China 1 (Taiwan) | On the map of the app they are places of their own |
| Monaco 8, Azerbaijan 1 (Baku) | Gaps in OpenStreetMap, or areas without a code there |

Vietnam needs special care. It went from 63 to 34 provinces in 2025, and the list still has the 63.

## What counts as first level

The highest level of government below the state that covers the country, as its own law has it on the date of the
data. ISO 3166-2 is where the list starts, not what decides it.

- Units with a special status at that level count, such as capital cities and autonomous republics.
- Groups made only for geography or statistics do not. Such countries use the next level: Indonesia its provinces.
  ISO lists two levels for 29 countries, and each of those gets a decision.
- A territory that is a place of its own on the map is not also a subdivision of its ruler.
- A country without subdivisions is recorded as having none, so that it differs from one that is missing.
- Slovenia has its 212 municipalities. A quiz may later use its 12 statistical regions, so a country can have a
  second, named **quiz set**, made by joining units. Only Slovenia gets one now. **(call)**
- Subdivisions follow the country borders of the app. Crimea and Sevastopol belong to Ukraine. Where a government
  that is not recognised has divisions of its own, those of the recognised one are used. **(call)**

## Approaches

| Approach | Trade-off |
|---|---|
| **OpenStreetMap, checked against the others (picked)** | Nearly complete, one method for all countries; share-alike licence, and anybody can edit it |
| geoBoundaries | Often from official sources, but older, and up to 200 sets of terms and styles |
| Natural Earth, corrected by hand | Public domain and fits today's borders, but over half of the countries need work |
| Official data of each country | The most authoritative, but about 200 sources to find, read and follow |

## The parts

**`data/subdivisions.toml`**, kept by hand like the other files in `data`. It has decisions, not copies of the
sources: the level of a country, units to add, remove or rename, quiz sets, and approved failures of checks. Each entry
has a reason and a link.

**A command `subdivisions`** in `atlas-build`, which does this in order:

1. Makes the list of each country from ISO and the decisions.
2. Takes borders from an OpenStreetMap snapshot with a fixed date and checksum, matched by ISO code or by the
   relation named in `subdivisions.toml`.
3. Cuts them to the shape of the country in `world.ecu`. OpenStreetMap borders reach into the sea.
   Narrow strips that are left go to the unit beside them, as the historical maps do.
4. Simplifies borders once for both neighbours, so that no gaps appear.
5. Adds names and facts from Wikidata by its id.
6. Runs the checks and writes the file and a report.

**`assets/subdivisions.ecu`**, a file of its own that comes with the app. For each unit it has a stable key, its
country's key, name, other names, type, facts, shape and where its capital is; for each country, its state and the
date of the data. The key is the ISO code, or one made up in `subdivisions.toml` where there is none. Quiz scores
will depend on keys, so they never change their meaning. **(call)**

## Checks

| Check | Fails if |
|---|---|
| List | a unit is missing, extra or there twice |
| Date | Wikidata says a unit ended, or OpenStreetMap and ISO disagree about a code |
| Cover | gaps are over 2.5% of the country, or overlaps over 0.5% |
| Area | it differs from Wikidata by over 10% **(call)** |
| Shape | under 80% is shared with the same unit in another source |
| Name | there is no English name, or two units of a country share one |
| Capital | it is outside its unit, unless that is approved |

The owner set the limits for gaps and shapes after the trial, on 2026-12-28. A second source that is itself older causes false alarms;
those are approved by hand with a reason.

Each country ends as one of:

- **Checked:** everything passed or was approved. Only these can be in the quiz.
- **Unchecked:** it has data, but something is open. The layer may show it if it says so.
- **None:** it has no subdivisions. The owner allows very small countries as an exception, even if they have some.

Small units on a frontier may be distorted, as the outlines of countries stay as simple as they are. The owner accepted
this after the trial.

## Order of work

1. **Trial** with Ukraine, Latvia, Indonesia, Norway, the United Kingdom and Slovenia, and Vietnam because of what was found. **(call)**
   It ends with a picture of each country and a report, for the owner to see. If borders from OpenStreetMap turn out
   unusable, the approach is chosen again.
2. **The lists** of all countries, with the 29 that have two levels decided.
3. **All borders and facts**, and the checks.
4. **Review** of what failed, large countries first. The owner is asked only about political or unclear cases.
5. **Watching for changes:** the monthly job compares the lists with Wikidata and OpenStreetMap and reports
   differences in the issue it already uses. It never changes the data, and never holds back `world.ecu`.

## Constraints

- **Licence.** ODbL asks for credit and for the same licence on adapted data that is published. The file is kept
  apart, has a notice in the README and in About, and can be rebuilt with the command. How this fits with geoBoundaries
  and with the CC BY-SA parts of the app is checked before the first release. geoBoundaries is only compared with;
  if a border is ever copied from it, the terms for that country are checked first.
- The existing files, scores and practice progress do not change.
- Starting the app does not get slower: the file is read only when it is needed.
- Aim for at most 10 MB, with one level of detail fewer if that is needed. **(call)**
- `atlas-core` stays free of GTK.

## Testing

- Each check has a test with a small made-up country that fails it.
- The finished file is tested for places whose unit is known, among them Simferopol, Sevastopol and Sukhumi.
- Every place in `world.ecu` is checked, unchecked or none.
- Building twice from the same sources gives the same file.

## Left to the builder

Where the snapshot is taken from, the format inside the file, how borders are simplified, and the look of the report.
