# Map colours from the desktop theme

Status: approved 2026-12-26.

**Why.** The window follows the GNOME theme (on the author's system, Matugen colours from the
wallpaper), but the map has fixed colours and looks foreign in it.

**Goal.** Sea, countries, borders, labels and the selection outline come from the theme, in light and
dark style, with any accent.

**Not goals.** A setting, reading Matugen's files, live reload of `gtk.css` (GTK reads it once; the
author's theme script restarts libadwaita apps).

## Design

- Read `accent_bg_color`, `accent_color`, `window_bg_color` and `window_fg_color` from GTK. If one is
  missing, use Adwaita's value.
- Countries: six shades in a band of hues around the accent, varying hue and lightness. Never red or
  grey: the band moves to the nearest hues that are not red, and saturation has a floor.
- Sea: the window background with a hint of accent. Borders and label halos: from the background.
  Labels: the foreground.
- Selection outline: the theme's accent.
- Conflict reds, disputed grey and the legend stay as they are, since they carry meaning.
- Tests sweep accents in both styles: readable labels, distinct countries, no reds or greys.

## Approaches

- **Theme family (picked):** shades around the accent. Fits the desktop best; less contrast between
  countries than before.
- **Tinted variety:** the old hues nudged towards the accent. Easier to tell apart, fits less well.
