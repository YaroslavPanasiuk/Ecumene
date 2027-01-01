# Reminders of country, capital and flag: design

Date: 2027-01-01. Status: approved 2027-01-01.

Extends [sounds and lessons](2026-12-27-game-sounds-and-lessons-design.md) and the "both flags" part of
[repeating mistakes](2026-12-27-repeat-mistakes-design.md). Items marked **(call)** were settled while writing
this up and not discussed.

## Intent

Every guess teaches: whatever was asked, the player is reminded where the country is, what its capital is and
what its flag looks like.

## After a wrong guess

- In Location, Flag and Capital questions alike, the explanation shows the clicked and the right country, each
  with its name, flag and "Capital: …". The right one is marked on the map, as before.
- If time ran out, only the right country is shown.
- A mistake that ends the game shows the same in the result.
- The five seconds and going on with a click or Space stay as they are.

## After a right guess

- The next question comes at once. A small card in a lower corner shows a tick, the flag, the name and the
  capital for about four seconds, or until the next guess. The country shines for as long as the card is there.
- The card hides at once, and the country stops shining, if the next question is about the same country. In
  mixed games it would give the answer away.
- The card never takes clicks from the map. **(call)**
- The last right answer of a game shows no card, as the result takes its place. **(call)**

## Rules for both

- A flag or capital that is not known, as on some old maps, is left out.
- Questions about natural places stay as they are. A country clicked by mistake in one is only named. **(call)**
- Scores, clocks and the order of questions do not change.

## Approaches

| After a right guess | Trade-off |
|---|---|
| **A card beside the next question (picked)** | Keeps the pace and best times; can be overlooked |
| A pause of two seconds that a click skips | Is looked at; adds over six minutes to a game of 195 countries |
| A card until a click | Best for studying; a click more for every question |

## Non-goals

A setting to turn reminders off, more facts, reminders for natural places, new data.

## Failure even if it works

- The card gives away the question that is being asked.
- An old timer hides a newer card or changes the marks of a later question.
- The explanation does not fit narrow windows, or moves the map.

## Testing

- Texts with and without capital and flag, and when the card has to hide.
- With a display: both explanations in narrow windows, the card after a right guess, its end after a guess and
  after its time, and mixed games that ask about the same country twice in a row.
