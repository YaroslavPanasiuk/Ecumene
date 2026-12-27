# Game sounds and lessons: design

Date: 2026-12-27. Status: approved 2026-12-27.

Extends [time and lives](2026-12-27-game-time-and-lives-design.md) and replaces its two seconds after a mistake.
Items marked **(call)** were settled while writing this up and not discussed.

## Intent

A mistake should teach something: the player has time to read what was wrong, and sees both names. Sounds tell
how a click went without looking at the top bar.

## Goals

- After a mistake with questions and lives left, the bar says "That was Mongolia. Kazakhstan is marked on the
  map", or "Time's up. Kazakhstan is marked on the map", for five seconds.
- A click on the map or Space goes on at once. It never counts as an answer. In the first half second it does
  nothing, so that a late or double click does not skip the lesson. Dragging and zooming do not skip it.
- Four short, soft sounds: right answer, mistake (also time up), game lost, everything answered.
- "Game Sounds" in the main menu, on by default and remembered.
- Without a working audio device the game is silent and otherwise the same.

## Non-goals

- Music, a volume control, a setting for the five seconds, changes to the result panel.

## Failure even if it works

- The end of a skipped lesson cuts a later one short, or resets the clock of a later question.
- Opening the audio device makes the map stutter, or keeps the device busy while nobody plays.

## Approaches

| Sound | Trade-off |
|---|---|
| **`rodio`, tones made in code (picked)** | No files or licences; needs ALSA |
| GTK's media player with files | Needs GStreamer and its plugins |
| Sounds of the desktop | Differ by theme, may be missing, none means "right" |

## Details

- A mistake on the last question with lives left sounds like a mistake, not like a lost game. A right last
  answer after earlier misses sounds like any right answer. **(call)**
- The device is opened on a thread of its own by the first sound, and closed after ten quiet seconds. **(call)**

## Testing

- Text of the lesson, when it can be skipped, which sound belongs to which verdict, and that the tones are
  short, never too loud, and start and end in silence.
- By hand: a game with lives, skipping, waiting, and the switch.
