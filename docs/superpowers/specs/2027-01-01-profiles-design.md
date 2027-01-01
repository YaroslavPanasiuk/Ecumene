# Profiles: design

Date: 2027-01-01. Status: approved 2027-01-01.

Items marked **(call)** were settled while writing this up and not discussed.

## Intent

People who share a device and take turns, such as a family, each keep their own progress. Someone who plays alone
notices nothing but one more menu item.

## What belongs to whom

- **To each profile:** what is known and the mistakes, best scores and times, played games, and the choices of the
  last game.
- **Shared:** everything else, such as layers, projection, country list, sounds and updates.

## Behaviour

- **Alone:** the only change is "Add Profile…" in the main menu. Existing progress belongs to the first person.
- **Adding:** the first time, a dialog asks for your name and the new one. After that, only the new one. The new
  profile starts empty, and the app switches to it.
- **Two or more:** in Learn, not in Explore, a button with the current name stands left of the main menu. Its menu
  lists the profiles with a mark at the current one, then "Add Profile…" and "Manage Profiles…".
- **Switching** is one click. Map colours, best scores and played games follow at once. The app remembers the last
  profile and never asks at the start.
- **During a game** and while its result is shown, profiles cannot be switched, added or managed.
- **Managing:** rename and delete. Deleting asks first and cannot be undone. The last profile cannot be deleted.
  With one left, the button goes away.
- **Reset Practice Progress** concerns the current profile and names it if there are two or more.
- Names are trimmed, not empty, at most 40 characters, and differ in more than case. **(call)**
- "Add Profile…" stays in the main menu with several profiles, so that Explore has it too. **(call)**
- In narrow windows the button shows an icon, with the name as its tooltip. Long names are shortened. **(call)**
- Switching calls off a game that is still loading. **(call)**

## Approaches

| Who is playing | Trade-off |
|---|---|
| **The last person, with a button to switch (picked)** | Never interrupts; someone may forget to switch |
| Ask at every start | Fewer mix-ups; a click each time, even just to see the map |
| Ask when a game starts | Fewest mix-ups; the most clicks |

| Where progress lives **(call)** | Trade-off |
|---|---|
| **The same settings keys under a path for each profile, and a practice file for each (picked)** | The first profile keeps today's path and file, so nothing has to be moved and older versions still find it |
| One file for each profile with everything | Easy to copy; best scores and played games would have to be moved out of the settings |
| Copying the current person's data in and out | Few changes; a crash while switching mixes or loses progress |

## Non-goals

Passwords, pictures, comparing people, syncing, export, settings of the app for each person.

## Failure even if it works

- Progress from before profiles is lost or goes to someone else.
- An answer or score is saved for the wrong person.
- Someone who plays alone has to deal with profiles.

## Testing

- Without a display: separate scores and practice, the first profile keeping old data, rules for names, deleting.
- With a display: when the button is shown, switching and back, the lock during a game, adding and deleting.
