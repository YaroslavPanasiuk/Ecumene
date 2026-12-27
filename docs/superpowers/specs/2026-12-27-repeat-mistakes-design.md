# Unlimited lives, repeating mistakes, and both flags: design

Date: 2026-12-27. Status: approved 2026-12-27.

Extends [time and lives](2026-12-27-game-time-and-lives-design.md) and
[practising](2026-12-27-practice-design.md), whose rules hold unless this says otherwise. Unlimited lives and
asking missed questions again were non-goals of the first; the owner has now asked for them. Items marked
**(call)** were settled while writing this up and not discussed.

## Intent

Games that teach and not only score: play without running out of lives, repeat a set of questions until all are
answered, and learn from a wrong click on a flag question.

## Unlimited lives

- "Lives" becomes a list: 1 (default), 3, 5, 10, Unlimited, Custom. Custom opens a field for 1 to 99.
- The top bar shows `♥ ∞`; screen readers hear "Unlimited lives". **(call)**
- Each question is asked once. The game ends after the last one: "You reached the end", or "You answered
  everything!" without misses.
- Unlimited games have best scores of their own. Those of other games stay valid.
- A remembered number of lives stays as it was, 99 too. **(call)**

## Repeat Mistakes

- A switch under Rules, off by default and remembered.
- A missed question comes back after three others, or sooner if fewer are left. The game ends once each was
  answered rightly.
- It works with Random and Weak Spots First, and any topic, map, number of questions and time limit.
- "Lives" is hidden while it is on, but keeps its choice.
- There are no best scores. The result says "42 of 57 right first time" instead of the score.
- My Mistakes always repeats, so the switch is hidden there. Its result has the same new line. **(call)**
- The folded rules mention "Mistakes are repeated". **(call)**

## Both flags

- After a wrong click on a flag question, the flags of the clicked and of the right place are shown, each with
  its name, in the top bar and in the result.
- If time ran out, or the clicked place has no flag that can be shown, it is as before.
- It works on old maps too.

## Approaches

| Repeating | Trade-off |
|---|---|
| **A switch under Rules (picked)** | Goes with every order of questions |
| A fourth choice of "Which Questions" | Easy to find, but not possible with Weak Spots First |
| Part of unlimited lives | One choice fewer, but no endless game without repeats |

## Non-goals

A new entry among the ready games in Learn, best times for games that repeat, repeating with limited lives.

## Failure even if it works

- Old best scores are lost, or games with other rules share one.
- The two flags can be mistaken for each other, or do not fit into narrow windows.
- A game that repeats never ends, or ends with a question unanswered.
