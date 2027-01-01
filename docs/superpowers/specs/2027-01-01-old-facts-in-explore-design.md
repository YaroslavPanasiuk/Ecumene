# Capitals and flags of earlier years, in Explore and for every map from 1815

**Why.** Explore should teach what Learn asks about. Capitals and flags of old states were only in games, and the maps
of 1880 and 1989 had none.

**What.**

- Selecting a state of an earlier year shows its flag, a row "Capital", and a star on the map at the capital, as for
  today's countries. Hovering shows the flag and the capital. This holds for every year with data, also before 1815.
- 1880 and 1989 get capitals and flags for all their states, each checked against its Wikipedia article. Where there is
  no answer, the list says why and the app shows nothing.
- Gaps in 1815 are looked at again, major states first, also in articles about the flag itself.
- A flag that a source shows without saying when it was used is marked as undated. Explore shows it with the note
  "Flag: date uncertain". Games never ask for it.
- Flags known to be from another time stay out.
- Games can ask for capitals and flags of 1880 and 1989.

**Not included.** Flags before 1815, several capitals per state.

**Approaches.**

1. *Undated flags marked, in Explore only* (chosen): many more flags, and nothing unsure is asked or scored.
2. *Only flags with a proven year:* simplest, but leaves 1815 mostly without flags.
3. *Any flag of the article:* most flags, but shows wrong ones, such as the Qing flag of 1889 in 1815.

**How.** Entries stay in `data/old_facts.toml`; a flag may say `undated = true`. The position of a capital, so far only
used for checks, goes into the history file, whose format version rises.
