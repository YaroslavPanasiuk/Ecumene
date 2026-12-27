# Progress Map Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax.

**Goal:** In Learn, the map shows how well the player knows each country, and a click on one offers a game about its
continent.

**Architecture:** `atlas-core` turns the confidence that is already kept into four steps for every place of a world.
`MapView` gets these steps and colours places through the per-place colours that games use, but keeps hovering and
names as usual. `progress_ui.rs` has the legend, the choice of topic and the popover; `Window` connects them.

**Tech Stack:** Rust, GTK 4.14, libadwaita 1.7 (`adw::ToggleGroup`), gettext.

**Spec:** `docs/superpowers/specs/2026-12-27-three-modes-design.md`, "Progress colours", step 4 of "Order of work"

## Global Constraints

- `practice.json`, settings and best scores keep their names and meaning. There is no new setting.
- How confidence is counted does not change, nor do the rules of games.
- Red and hatching are never used for progress. "Not asked" has no hue.
- `atlas-core` stays free of GTK. All interface text goes through `tr` or `trf`.
- Works at 360 × 300, in light and dark, by keyboard and screen reader. No CPU use while idle.
- Tests that open a window run with `GSETTINGS_BACKEND=memory`, inside `nix develop`, in a headless session.
- Work on a branch `progress-map`. Commit messages follow the repository: one plain sentence.

## Decisions

- The hue is a fixed green, 150° in Oklch. Blue would look like rivers and, in many themes, like the sea.
- Learn always shows borders, and never natural places, disputes or conflicts, whatever Layers says: without borders
  there is nothing to colour, and a river's card would hide the country's. The choices in Layers do not change.
  Names of countries follow Layers.
- The card in Learn has only the name and the step, not the flag, capital or population.
- The legend counts the countries of each step, such as "Known 41". Countries cannot be reached with the keyboard on
  the map, so this is how the keyboard and a screen reader get at the progress. Countries without a question are not
  counted.
- "Play Europe" uses the list of countries that the map shows, so that the clicked country is in it. With the usual
  list, it is the same game as "Countries of Europe" and has the same best score. It counts as the last game.
- The chosen topic is kept until the window closes. It starts as Location.
- While the popover is open, a click elsewhere only closes it, as with every GNOME popover.
- "Practise" on the map is not the list of Practise Mistakes: a missed country leaves "Practise" after one right
  answer, but stays a mistake until three in a row. The design sets both rules.

## Review Focus

1. An old map is still on the screen after switching from History to Learn: it never gets today's progress colours, and
   they appear once today's map is there. (Task 3)
2. New data, another list or another projection arrives while Learn is open, also with the popover open: colours match
   the new numbering of places, and the popover closes. (Tasks 3 and 4)
3. The progress changes, by a game or by a reset: colours, legend and card follow at once. (Task 3)
4. Small countries, which are drawn as dots, show their step and can be clicked. (Tasks 2 and 4)
5. A click on the sea, on plain land or on a country without a question, or while a game loads: no empty popover, no
   button for a game without questions, and never two games. (Task 4)

## Files

| File | Change |
|---|---|
| `crates/atlas-core/src/progress.rs` | `Step`, and the steps of a world |
| `crates/atlas-core/src/setup.rs` | `can_ask` becomes `pub(crate)` |
| `crates/atlas-app/src/map/colors.rs` | the colours of steps |
| `crates/atlas-app/src/map/mod.rs`, `map/render.rs` | the map takes steps; dots |
| `crates/atlas-app/src/progress_ui.rs` | new: legend, topics, popover |
| `crates/atlas-app/src/hover_card.rs`, `layers.rs` | the card and the layers of Learn |
| `crates/atlas-app/src/window.rs`, `window/game.rs`, `main.rs` (the module), `style.css` | to match |
| `README.md`, metainfo, `po/ecumene.pot` | to match |

---

### Task 1: The steps

**Interfaces, produced**, in `atlas_core::progress`:

- `enum Step { NotAsked, Practise, Learning, Known }` with `ALL` in this order, `Clone, Copy, Debug, PartialEq, Eq`
- `Progress::step(&self, id: &str) -> Step`
- `steps(world: &World, topic: Topic, progress: &Progress) -> Vec<Option<Step>>`, by place number; nothing for a place
  without a question on the topic

- [ ] **Step 1: Write the failing tests** in `progress.rs`, with the helper `after`:

```rust
#[test]
fn steps_follow_the_confidence() {
    let step = |answers: &[bool]| after(answers).step("flag:FRA");
    assert_eq!(step(&[]), Step::NotAsked);
    assert_eq!(step(&[false]), Step::Practise, "its confidence is also 0");
    assert_eq!(step(&[true, true, true, false]), Step::Practise);
    assert_eq!([step(&[true]), step(&[true; 2]), step(&[false, true])], [Step::Learning; 3]);
    assert_eq!(step(&[true; 3]), Step::Known);
}
```

  `limits_belong_to_the_higher_step`: read from JSON, a confidence of 0.39 is `Practise`, 0.4 and 0.74 are `Learning`,
  0.75 and 7.0 are `Known`; a record without any answers is `NotAsked`.
  `each_place_has_the_step_of_its_question`: in `playable_world()`, with one place that has no flag and
  another with a noted flag question, `steps(.., Topic::Flag, ..)` is `None` for the first, the noted step for the
  second, and has one entry per place. The answers to `find-places` and `flag@1914` questions with the same key do not
  count.
- [ ] **Step 2: Run** `cargo test -p atlas-core progress`. Expected: does not compile, no `Step`.
- [ ] **Step 3: Implement.** A question counts as asked if `right + wrong > 0`. `steps` uses `setup::can_ask`, so that it
  agrees with the games.
- [ ] **Step 4: Run** `cargo test -p atlas-core`. Expected: all pass.
- [ ] **Step 5: Commit** "Sum up what the player knows in four steps".

### Task 2: The map in progress colours

**Interfaces, consumed:** `Step`. **Produced:**

- `Theme::step(&self, step: Step) -> Rgb`
- `MapView::set_progress(&self, steps: Option<Vec<Option<Step>>>)`, by place number; it redraws only if something has
  changed. `set_atlas` clears it. A look, which a game has, goes before it.
- `Layers::learning(self) -> Layers`: borders on; areas, today's borders and geography off; names as they are

Starting values, as lightness and strength at hue 150. Correct them if a test or a look at the map asks for it:

| Step | Light | Dark |
|---|---|---|
| Not asked | `empty_land()` | `empty_land()` |
| Practise | 0.79, 0.08 | 0.40, 0.05 |
| Learning | 0.70, 0.12 | 0.49, 0.09 |
| Known | 0.60, 0.13 | 0.58, 0.13 |

- [ ] **Step 1: Write the failing tests.** In `colors.rs`, over all of `themes()`, `steps_can_be_told_apart`:
  - each two steps, and each step and the sea, are at least 0.07 apart by `distance`;
  - from one step to the next the Oklch lightness falls by at least 0.05 in light themes and rises by as much in dark;
  - "Not asked" has a strength below 0.02, and the others a hue from 130 to 170;
  - no step is nearer than 0.1 to `conflict(shade, outdated, dark)` for any shade;
  - the contrast (WCAG) of `theme.text` on every step is at least 3.

  In `layers.rs`, `learn_shows_only_countries`: `learning()` of layers with everything on, and with everything off but
  geography. In `map/mod.rs`, ignored with "needs a display", `another_world_has_other_progress`: after `set_progress`
  and `set_atlas`, the steps are gone; `set_look(Some(..))` and `set_look(None)` keep them.
- [ ] **Step 2: Run** `cargo test -p atlas-app steps_can`. Expected: does not compile, no `Theme::step`.
- [ ] **Step 3: Implement the colours and the map.** In `draw_shapes`, `marks`, the coasts and the bands take the colour
  of the step where there is no look; `None` looks like `NotAsked`. In `render.rs`, a dot has the colour of its step,
  with a ring in `theme.coast` of that colour instead of the border's, as a pale dot would be lost on the sea.
- [ ] **Step 4: Run all tests of the app**, also the ignored ones. Expected: all pass.
- [ ] **Step 5: Commit** "Let the map show progress".

Until Task 3 uses them, `set_progress` and `learning` would be unused, which the lint refuses. If so, commit Tasks 2
and 3 together.

### Task 3: Colours, legend and topics in Learn

**Interfaces, consumed:** `steps`, `set_progress`, `Layers::learning`. **Produced**, in `progress_ui.rs`:

- `step_name(step: Option<Step>) -> String`: "Not asked", "Practise", "Learning", "Known", and "No question" for none
- `Panel { pub root: gtk::Box, .. }` with `new(chosen: impl Fn() + 'static)`, called when another topic is chosen,
  `topic(&self) -> Topic` and `show(&self, steps: &[Option<Step>])` for the counts
- `HoverCard::follow(&self, map: &MapView, world: &World, progress: Option<&[Option<Step>]>)`: with progress, the card
  has the name and `step_name`, and no flag
- `Window::show_progress(&self)`

```
┌───────────────────────────────┐
│ ░ Not asked 98  ▒ Practise 12 │
│ ▓ Learning 41   █ Known 44    │
│ [ Location | Flag | Capital ] │
└───────────────────────────────┘
```

- [ ] **Step 1: Write the failing tests** in `window/game.rs`, ignored with "needs a display":
  - `learn_shows_progress`: with France noted right three times by location and wrong by flag, Learn has France `Known`
    on the map and 1 in the legend at "Known". Choosing Flag makes it `Practise`. The four counts add up to the places
    with a question. The old legend is hidden, also with conflicts and disputes on. In Explore the map has no
    progress, the panel is hidden, and the layers are those of the settings again.
  - `an_old_map_has_no_progress`: from History with 1914 to Learn, the map has no progress while `atlas.year()` is
    1914, and has it once today's is there.
  - `progress_follows_the_map`: in Learn, another `country-list` and another `projection` each end with one step per
    place of the new world, France still `Known`.
  - `progress_follows_the_player`: in Learn, a right answer in a game changes the map's steps after the game is left,
    not during it; the panel is hidden during it. `forget_practice` makes all `NotAsked`.
  - `the_card_tells_the_step`: `follow` with a hovered France, then with a hovered place without a flag while Flag is
    chosen: "Known", "No question", no flag and no capital in either.
  - `the_panel_fits_a_narrow_window`: at 360 × 300 with the games closed, the panel and "Games" are inside the map,
    do not overlap, and no text is cut off.
- [ ] **Step 2: Run them.** Expected: they do not compile, no `progress_ui`.
- [ ] **Step 3: The panel.** At the bottom left of the map, with the style of `.legend`: a grid of two by two entries, then
  an `adw::ToggleGroup` with the three topics of `Topic::COUNTRIES`, named by `topic_name`. The swatches are
  `gtk::DrawingArea`s that fill with `Theme::of(self).step(..)`, so that they cannot differ from the map; they redraw
  when the style becomes dark or light. A thin line of `currentColor` sets the pale ones off.
- [ ] **Step 4: The window.** `show_progress` gives the map and the panel the steps of the shown world if `is_learning()` and
  the world is today's, or takes them away, and resets the card. `arrange` calls it, as that runs whenever the
  games are updated; `show_projected` calls it after `set_atlas`. `show_layers` uses `Layers::learning` and
  explains no areas in Learn. Entering Learn also clears the map's spotlight.
- [ ] **Step 5: Run all tests of the app**, also the ignored ones. Expected: all pass.
- [ ] **Step 6: Commit** "Colour the map in Learn by what the player knows".

### Task 4: A game from the map

**Interfaces, consumed:** `Panel::topic`, `step_name`, `Window::start_game`. **Produced:**

- `progress_ui::offers(catalog: &Catalog, key: &str, topic: Topic, list: CountryList) -> Vec<(Continent, Setup)>`: the
  games about the continents of a place that have a question, with the other rules of `Ready::World`
- `progress_ui::Popover { pub root: gtk::Popover, .. }` with
  `new(chosen: impl Fn(Setup) + 'static)` and
  `present(&self, at: (f32, f32), name: &str, topic: Topic, step: Option<Step>, offers: Vec<(Continent, Setup)>)`
- `Window::play_setup(self: &Rc<Self>, setup: Setup)`, which `play` uses too: does nothing while a game loads, saves the
  setup as the last game, and starts it

- [ ] **Step 1: Write the failing tests.** In `progress_ui.rs`, with the bundled world:
  `a_country_offers_its_continents`: France by location with the ISO list is Europe alone and equals
  `Ready::Europe.setup()`; Russia is Asia and Europe; Antarctica by capital is nothing.

  In `window/game.rs`, ignored with "needs a display":
  - `a_click_in_learn_offers_a_game`: a click on France opens the popover with "France", "Location: Not asked" and "Play
    Europe", and no details. Activating the button starts that game, the popover closes, and `last_game` is its setup.
    After leaving, Learn is there with the games. With the topic Flag, the game asks for flags. A dot, such as Malta
    at the zoom of the whole world, opens it too.
  - `a_click_beside_countries_offers_nothing`: a click on nothing leaves the popover closed. In Explore a click on
    France shows its details and no popover.
  - `the_popover_goes_with_its_map`: with it open, each of another mode, another `country-list` and a game started from
    the pane closes it. While a game loads, its button starts nothing.
  - Change `learn_shows_the_games`: a click on the map selects nothing, and the games stay.
- [ ] **Step 2: Run them.** Expected: they do not compile, no `offers`.
- [ ] **Step 3: The popover.** Its parent is the overlay around the map, which places popovers by itself; it points at the
  click, or at the middle of the map if there is no pointer. It has the name as a heading, "Location: Learning"
  below, and one button for each offer, "Play {}" with `continent_name`. Escape and a click elsewhere close it, and
  the focus returns to the map.
- [ ] **Step 4: Connect it** in `Window::click`, and close it in `show`, `show_projected`, `show_side` and `begin_game`.
- [ ] **Step 5: Run all tests of the app**, also the ignored ones. Expected: all pass, with no GTK warnings about the
  popover when the window is destroyed.
- [ ] **Step 6: Commit** "Offer a game about the continent of a country".

### Task 5: Texts and a look at it

- [ ] **Step 1: Texts.** README and metainfo say that Learn shows what the player knows. Run `po/update.sh`.
- [ ] **Step 2: Check everything** in `nix develop -c`: `cargo fmt --check`, `cargo clippy --workspace --all-features
  --all-targets -- -D warnings`, `cargo test --workspace --all-features`, and the ignored tests.
- [ ] **Step 3: Look at it running** with a practice file that has all four steps, in a data folder of its own and
  never the user's. Light and dark, the default theme and the user's own, 1200 × 720, 760 and 360 × 300: the steps
  are easy to tell apart, names can be read on all of them, and small islands show theirs. Also as pictures without
  colour, where the order of the steps must still be seen.
- [ ] **Step 4: Measure** as in `docs/performance.md`: panning in Learn stays at 60 frames per second, and there is no
  CPU use while nothing happens.
- [ ] **Step 5: Commit** "Describe the progress map".
