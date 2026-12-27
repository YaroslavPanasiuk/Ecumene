# Time and lives in games: design

Date: 2026-12-27. Status: approved 2026-12-27.

Extends the [game modes](2026-12-26-game-modes-design.md), whose rules hold unless this says otherwise. Timer
and lives were non-goals there; the owner has now asked for them. Items marked **(call)** were settled while
writing this up and not discussed.

## Intent

A game can put the player under time pressure and can forgive mistakes. The time of a game is measured, so
that there is something left to beat once every question can be answered.

## Goals

- An optional time limit for each question, shown as a shrinking bar.
- A number of lives. The default of 1 is the game as it was.
- A running stopwatch, and a best time that decides between equal scores.

## Non-goals

- A limit for the whole game, pausing, unlimited lives, winning lives back, asking missed questions again.

## Failure even if it works

- Records from before are lost, or a game with other rules competes with them.
- A right click is counted as too late although the bar still showed time.
- The clock of a game that was quit or replaced ends or changes the next one.

## Approaches

| Out of time | Trade-off |
|---|---|
| **It is a mistake (picked)** | Costs a life, like a wrong click; the score keeps its meaning |
| The question is only skipped | Gentler, but a second kind of miss without a price |

| Missed question | Trade-off |
|---|---|
| **Gone (picked)** | A full score takes a game without mistakes |
| Comes back later | Better for learning, but its answer was just shown, so most scores would be full |

| Where the rules live | Trade-off |
|---|---|
| **Lives and clock in `atlas-core`, given the time from outside (picked)** | Testable without waiting or GTK |
| Timers in the window | Less code to pass time around, but the rules could only be tested by hand |

## The menu

Under "Questions" in the section "Game":

- **Time per Question:** No Limit (default), 5, 10, 20, 30, 60 seconds, or Custom, which opens a field for a
  number of seconds, as for questions.
- **Lives:** a row with − and +, from 1 (default) to 99.

Both are remembered. The last line reads "57 questions · Best: 55 in 4:10".

## During a game

- **Bar:** thin, over the full width under the question. It shrinks smoothly, is full again with each question,
  and is red for the last quarter. Without a limit there is none.
- **Top right:** hearts left, count, stopwatch: `♥ 2   14/57   1:23`. No hearts in a game with 1 life.
- The stopwatch runs in every game, with or without a limit. Leaving the window does not stop any clock.
- **A mistake** is a wrong click or running out of time. It costs a life.
- **With lives left**, the wrong click and the right answer are marked for two seconds, with "That was Laos" or
  "Time's up" instead of the question. The map moves only if the answer is out of view. Both clocks stand
  still and clicks do nothing meanwhile. Then the next question comes.
- A missed place turns gray once it has no questions left, like a guessed one; without graying out it stays
  open. The place that was clicked by mistake is as before again.
- The game ends with the last life or the last question. A mistake on the last question is not shown for two
  seconds first; the result comes at once and tells it. **(call)**

## The result

- The last life lost: "That was Laos" or "Time's up", then which answer is marked on the map, as before.
- The end reached: "You answered everything!" without misses, otherwise "You reached the end".
- "Score: 55 of 57 · 4:10", then "New best score!", "New best time!" or "Best: 55 in 4:02".
- The time counted is from the first question to the last right answer, without the pauses after mistakes, so
  that hesitating before a losing click does not hurt. At the end the stopwatch shows this time. **(call)**

## Records

- The higher score wins; between equal scores, the shorter time. Any time beats a record without one.
- Records are saved after each right answer, with the time so far, so that a game that is quit counts.
- Each time limit and each number of lives has records of its own. Without a limit and with 1 life, the key is
  the one from before, so existing records stay.
- Best times are kept beside `best-scores`, whose format does not change. **(call)** An older version of the app
  may raise a score without a time, so a time counts only together with the score it was made with.
- Times are kept in milliseconds and shown in whole seconds, rounded down. **(call)**

## Constraints

- `atlas-core` stays free of GTK and of clocks of its own. All text goes through `tr` or `trf`.
- The bar must not make the map redraw or move.
- The top bar still fits into narrow windows.

## Testing

- Rules: lives, running out of time, pauses, marks after a mistake, the end with and without misses.
- Records: old keys unchanged, new choices never share one, ties, records without a time.
- By hand in the running app: a game with a limit and lives, one without either, and quitting during a pause.
