# Practising mistakes and weak spots: design

Date: 2026-12-27. Status: approved 2026-12-27.

Extends the [game modes](2026-12-26-game-modes-design.md) and
[time and lives](2026-12-27-game-time-and-lives-design.md), whose rules hold unless this says otherwise. Items
marked **(call)** were settled while writing this up and not discussed.

## Intent

The owner wants games that focus on earlier mistakes and on places that were never or rarely guessed.

## The menu

A row "Which Questions" at the top of the section "Game" **(call: "Questions" is already the row for their
number)**, remembered like the others:

- **Random** (default): as before.
- **Weak Spots First:** a weighted draw. An unknown question is ten times as likely to come next as a
  well-known one. Lives and time as usual; best scores of its own.
- **My Mistakes:** only questions that were missed and not answered rightly three times in a row since. There
  are no lives and no best scores. The last line counts them or says "No mistakes to practise here".

All work with the chosen topics, continents, map, number of questions and time.

## What is remembered

- Every game teaches, whatever its mode. Each question counts by itself: a country's location, flag and
  capital are three. Old maps count by year.
- Confidence goes from 0 to 1. A right answer moves it 40% of the way to 1; a mistake cuts it to a third.
- Also: how often it was right and wrong, right answers in a row, and the time of the last answer.
- Running out of time is a mistake. A wrong click counts against the question, not against what was clicked.
  Quitting counts as nothing.
- Kept in `practice.json` in the app's data folder, under permanent names and not numbers, saved after each
  answer. A damaged file is set aside, not overwritten. **(call)**
- "Reset Practice Progress…" in the main menu asks first, then forgets it all. Best scores stay.

## My Mistakes

A missed question is explained as usual and comes back after three others, or later if there are fewer. The
game ends once each was answered rightly. "Play Again" with nothing left says so.

## Approaches

| Missed again | Trade-off |
|---|---|
| **Comes back in the same game (picked)** | Teaches best; practice without a score |
| Asked once, with lives | Simpler, but the first mistake may end it |

| Weakness | Trade-off |
|---|---|
| **One number that starts at 0 (picked)** | Unseen and missed places are weak alike |
| Due dates, as in Anki | Suits daily study; the saved times leave it possible |

## Non-goals

Due dates, statistics, syncing, recovering mistakes from before this existed.

## Failure even if it works

- Old best scores are lost, or games of different modes share one.
- New map data mixes up which places are known.
- The menu promises another number of questions than the game asks.
