# Capitals and Flags of Earlier Years in Explore Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Explore shows the capital and flag of states of earlier years, and every map from 1815 has them.

**Architecture:** `data/old_facts.toml` stays the checked list. The history file also gets where a capital is, and
whether the year of a flag is unproven. `Place::flag` keeps serving games and hides such flags; Explore asks
`Place::shown_flag`.

**Tech Stack:** Rust 2024, GTK 4, libadwaita, postcard + zstd, gettext.

**Spec:** `docs/superpowers/specs/2027-01-01-old-facts-in-explore-design.md`

## Global Constraints

- `atlas-core` stays free of GTK. All interface text goes through `tr` or `trf`.
- Games never ask for, or show, a flag that is undated.
- Flags known to be from another time stay out. A gap has a reason in `[[none]]`.
- If something changed during the year, what was in use for most of it counts.
- Run inside `nix develop`. `cargo fmt --check` and `cargo clippy --workspace --all-features --all-targets -- -D
  warnings` pass after each task.

## Review Focus

1. A colony has the same picture as its ruler, whose flag is undated: menu and game still count the same. (Task 1)
2. The projection is changed while an old map is shown: the star stays at the capital. (Task 1)
3. A capital lies just outside the coarse outline of its state: the star is still drawn there. (Task 1)
4. A state has an undated flag, and a game asks for its capital: no flag appears in the answer. (Task 1)
5. A state has neither: the pane has no empty row and the hover card no gap. (Task 2)

## Task 1: Positions and undated flags in the data

**Files:** `crates/atlas-core/src/{history,model,fixtures,setup}.rs`, `crates/atlas-build/src/{old_facts,history}.rs`

**Produces:** `State.capital_at: Option<Pt>`, `State.flag_undated: bool`, `State::flag(&self) -> Option<&[u8]>`,
`Past.flag_undated: bool`, `Place::shown_flag(&self) -> Option<&[u8]>`, `VERSION = 5`; `undated = true` in `[[flag]]`.

- [ ] Failing tests: `into_world` sets `capital_at`; an undated flag is in `shown_flag` and not in `flag`; `known` and
  `Catalog::new` agree if a ruler's flag is undated; `into_projection` moves the capital of an old state; `apply`
  fills `capital_at` with the projected `at`, and `flag_undated`.
- [ ] Implement, run `cargo test -p atlas-core -p atlas-build`, commit.

## Task 2: Explore shows them

**Files:** `crates/atlas-app/src/{pane,hover,hover_card,window,search_ui}.rs`, `po/`

- [ ] Failing tests: the pane of a state has the row "Capital", and "Flag: Date uncertain" if undated; without either it has no such rows; the
  hover card has the capital in its second line.
- [ ] Implement, collect texts with `po/update.sh`, run `cargo test -p atlas-app`, commit.

## Task 3: 1989 and 1880

**Files:** `data/old_facts.toml`, `crates/atlas-core/tests/history_data.rs`, `assets/history.ecu`

- [ ] Failing tests: 1880 and 1989 have all three topics. 1880: Ottoman Empire "Constantinople", British Raj
  "Calcutta". 1989: Federal Republic of Germany "Bonn", Nigeria "Lagos", Burma "Rangoon".
- [ ] Check 283 states against their articles and the articles about their flags. Look at all flags on one sheet.
- [ ] Rebuild `history.ecu`, run all tests, commit.

## Task 4: Gaps of 1815, 1914 and 1938

- [ ] Read the reasons under `[[none]]` again with the articles about the flags. Undated flags become entries with
  `undated = true`. Rebuild, test, commit.

## Task 5: Try it and describe it

- [ ] Run the app on an old map and take a picture; update `README.md`, the metainfo file; review; merge.
