# Game Sounds and Lessons Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Mistakes are shown for five seconds with both names and can be skipped, and games have sounds.

**Architecture:** The window's `follow` stays the one place that reacts to verdicts. It shows the lesson and asks a new `sound.rs` to play. That module makes the tones and plays them on a thread of its own.

**Tech Stack:** Rust 2024, GTK 4, libadwaita, GSettings, rodio (feature `playback` only).

**Spec:** `docs/superpowers/specs/2026-12-27-game-sounds-and-lessons-design.md`

## Global Constraints

- Lesson 5 s, not skippable in the first 500 ms. Audio device closed after 10 quiet seconds.
- All interface text goes through `tr` or `trf`. `atlas-core` does not change.
- `crates/atlas-app/src/updater.rs` has changes by the owner that are not committed. Do not touch it.
- Each task ends with tests, `cargo fmt --check` and clippy with `-D warnings` inside `nix develop`.
- Nothing is committed until the owner asks for it.

## Review Focus

1. A lesson is skipped and the next question is missed within five seconds: the second lesson lasts its full time. (Task 1: the timer checks `game_steps`; by hand)
2. Time runs out just as the player clicks: the lesson stays. (Task 1, `a_lesson_cannot_be_skipped_by_a_late_click`)
3. The click that skips is on a country: it is not judged. (Task 1, by hand)
4. No audio device: one warning at most per attempt, no crash. (Task 2, by hand)
5. A mistake on the last question with lives left is no lost game. (Task 2, `every_verdict_has_its_sound`)

### Task 1: Lessons

**Files:** `crates/atlas-app/src/game_ui.rs`, `crates/atlas-app/src/window/game.rs`

**Produces:** `game_ui::lesson_text(clicked: Option<&str>, answer: &str) -> String`; `Window::skip_lesson(self: &Rc<Self>) -> bool`, whether a mistake is being shown; `can_skip(missed_at: Duration, now: Duration) -> bool`.

- [x] Tests for `lesson_text` (both texts of the spec) and `can_skip` (false at 499 ms, true at 500 ms); see them fail.
- [x] Implement. `LESSON` is 5 s. `Round` gets `missed_at`. The timer goes on only if `game_steps` is unchanged. `click_in_game` and Space on the map call `skip_lesson` first.
- [x] Tests pass.

### Task 2: Sounds

**Files:** create `crates/atlas-app/src/sound.rs`; modify `main.rs`, `window.rs`, `window/game.rs`, `settings.rs`, the schema, `Cargo.toml`, `flake.nix` (`alsa-lib` in both `buildInputs`).

**Produces:** `enum Sound { Right, Mistake, Lost, Everything }`; `Sound::samples(self) -> Vec<f32>`, mono at `RATE`; `Player::play(&self, Sound)`, which never blocks; `sound_of(Verdict, reached_end: bool, all_found: bool) -> Option<Sound>` in `window/game.rs`; settings key `game-sounds`, a boolean that is true by default.

- [x] Tests: `every_verdict_has_its_sound`; tones last under 1.5 s, peak at most 0.5, begin and end near 0, and differ; see them fail.
- [x] Implement, with the menu item `win.game-sounds` after the projections.
- [x] Tests pass.

### Task 3: Texts and the running app

- [x] README and `po/update.sh`.
- [x] `cargo test --workspace --all-features`, fmt, clippy, and the display tests.
- [x] `nix build`, and `lessons_wait_or_are_skipped` in a real window.
