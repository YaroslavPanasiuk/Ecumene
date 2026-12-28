# Known means ten: design

Date: 2026-12-28. Status: approved 2026-12-28.

Changes [the progress colours](2026-12-27-three-modes-design.md) and how
[practising](2026-12-27-practice-design.md) measures knowledge. Their other rules hold. Items marked **(call)** were
settled while writing this up and not discussed.

## Intent

"Known" is too easy: three right answers. "Practise", "Learning" and "Known" are greens that look alike. The owner
wants a country to earn "Known", and the map to show how far along each one is.

## The score

Each question has a score from 0 to 10. A right answer adds 1, up to 10. A mistake cuts it to a third, rounded
down: 10 and 9 become 3.

| Level | Score | Light theme | Dark theme |
|---|---|---|---|
| Not asked | none | grey, as before | grey, as before |
| Practise | 0–3 | yellow towards lime | the same, dimmer |
| Learning | 4–9 | light green, deeper with each answer | green, brighter with each answer |
| Known | 10 | strong dark green | bright green |

- Every point changes the shade a little. Between levels the change is larger, and largest before "Known".
- No orange or red: they mean conflicts and mistakes.
- The legend keeps its four counts. Practise and Learning show all their shades in a strip.
- The card on hover and the popover on a click give the score: "Learning, 6 of 10". "Not asked" and "No question" have
  none.
- "Weak Spots First" follows the score: a question at 0 or never asked is ten times as likely to come next as one at 10.
- "Practise Mistakes" and "My Mistakes" stay: a missed question leaves after three right answers in a row.

## Existing progress

An answered question without a score starts from its current run of right answers, at most 10. No answers are lost.
The old confidence is no longer used or saved. **(call)**

## Approaches

| After a mistake | Trade-off |
|---|---|
| **Cut to a third (picked)** | A slip costs much, but differs from never having known it |
| Back to 0 | Truly ten in a row, but one wrong click costs everything |

| Where the score lives | Trade-off |
|---|---|
| **A number of its own, replacing confidence (picked)** | One measure for map and games |
| Stricter limits on the old confidence | No new number, but it barely moves after five answers, so shades would not show it |

## Non-goals

A setting for the ten, forgetting with time, colours for natural places, changes to best scores or lives.

## Failure even if it works

- Saved answers are lost.
- A progress colour is taken for a conflict, or names of countries are hard to read on it.
- The map and the legend show different colours for the same score.
