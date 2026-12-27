# More Old Maps Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add maps of 1989, 1650, 565, 1880 and 1783 to the ten there are.

**Architecture:** A map is a year in `YEARS`, corrections in `data/history.toml` and texts in
`data/descriptions.toml`, from which `atlas-build` makes `assets/history.ecu`. The app and the games take
their years from there. Every task adds one year and leaves a complete, shippable file.

**Tech Stack:** Rust; no new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-26-historical-maps-design.md`, whose rules hold for the new years too.

## Global Constraints

- `history.ecu` stays under 5 MB. Its format and `world.ecu` do not change.
- The ten maps there are keep their states, dates and texts. A correction for a new year names its `years`.
- Descriptions are the first two sentences of the English Wikipedia article. Fetch slowly; never work around a limit.
- `YEARS_WITH_CONTINENTS` gains 1783, 1880 and 1989, but not 565 or 1650, whose maps lack much of the world.
- `MODERN`, for which every place of today needs a state or a reason, gains 1989.
- Every task ends with these passing through `nix develop -c`: `cargo fmt --check`,
  `cargo clippy --workspace --all-features --all-targets -- -D warnings`, `cargo test --workspace --all-features`,
  and the ignored test `the_real_list_fits_the_real_file`.
- Work on the branch `more-old-maps`, in its own worktree: others are changing the main one.

## Review Focus

- A state that exists on an old and a new map has the same dates on both (`dates_agree_with_the_descriptions`).
- Colonies of 1650, 1783 and 1880 have the colour of their ruler (points checked in Task 2, 4, 5).
- 1989 shows the world before 9 November: two German states, the Soviet Union, Yugoslavia (Task 1).
- Disputed land in 1989 (Western Sahara, Palestine, Cyprus, Namibia) follows a stated rule (Task 1).
- An article about a later state or a city does not describe an earlier one (read through in every task).

## What every task does

1. Add the year to `YEARS` in order, and to the other two lists as above. Add its points to
   `the_real_list_fits_the_real_file` and its number of states to `the_index_fits_the_maps`. They fail.
2. List its states with dates, article, ruler and groups. Correct wrong names, articles, rulers and dates.
3. Run `atlas-build descriptions`; read every new text; mend those that are cut, or about something else.
   Dates that a text gives more exactly than the source go into `data/history.toml`.
4. Run `atlas-build history --out assets/history.ecu`; read its report; look at the map.
5. All checks pass. Commit.

## What came out differently

- The corrections of all years were written and built together, as every build makes the whole file.
- `http::parallel` hands out one item at a time, and the build starts with the latest years: 1 minute instead of 2:20.
- Afghanistan in 1989 is one state. The source gives Kabul to the mujahideen and other cities to the Soviet Union.
- The Kingdom of Scotland in 1492 now ends in 1707 and not in 1608. Nothing else on the ten maps changed.
- In 1880 the source leaves the south-west of the United States and Western Australia empty; so does the map.

---

### Task 1: 1989

Points: Berlin's east (13.6, 52.4) "German Democratic Republic", Bonn (7.1, 50.7) "Federal Republic of Germany" or
the source's names for them, Kyiv (30.5, 50.4) the Soviet Union, Sarajevo (18.4, 43.8) Yugoslavia, Prague
(14.4, 50.1) Czechoslovakia. The year is shown as it was before the Berlin Wall fell on 9 November.

Rule for disputed land: who held it on the ground, as the source has it. Namibia is under South Africa until 1990.

- [x] Steps 1 to 5. Commit "Show the world of 1989".

### Task 2: 1650

Points: Delhi (77.2, 28.6) the Mughal Empire, Istanbul (29.0, 41.0) the Ottoman Empire, Isfahan (51.7, 32.6) the
Safavids, Mexico City (−99.1, 19.4) the Spanish Empire, Beijing (116.4, 39.9) the Qing.

- [x] Steps 1 to 5. Commit "Show the world of 1650".

### Task 3: 565

Points: Constantinople (28.9, 41.1) and Rome (12.5, 41.9) the Eastern Roman Empire, Ctesiphon (44.6, 33.1) the
Sasanians, Paris (2.3, 48.9) the Franks, Toledo (−4.0, 39.9) the Visigoths.

- [x] Steps 1 to 5. Commit "Show the world of 565".

### Task 4: 1880

Points: Berlin (13.4, 52.5) the German Empire, Delhi the British Raj, Rio (−43.3, −22.8) the Empire of Brazil,
Vienna (16.4, 48.2) Austria-Hungary, Kano (8.5, 12.0) the Sokoto Caliphate.

- [x] Steps 1 to 5. Commit "Show the world of 1880".

### Task 5: 1783

Points: Warsaw (21.0, 52.2) Poland-Lithuania, Philadelphia (−75.2, 40.0) the United States, Mexico City the
Spanish Empire, Beijing the Qing, Versailles (2.1, 48.8) France.

- [x] Steps 1 to 5. Commit "Show the world of 1783".

### Task 6: Texts, and a last look

- [x] README, the metainfo and the design say fifteen maps, from 1250 BC to 1989. The dates of the design's
  list are extended. `docs/performance.md` is measured again only if 1989 opens slower than 1938.
- [x] Open the app with each new year, in light and dark. Commit "Tell about fifteen old maps".
