# Performance

Measured with all conflicts shown, on the Nix package at 1200 × 720 with an Intel UHD (Comet Lake) GPU, inside a headless Sway
session at 60 Hz. Reproduce with `ecumene --bench-pan`, which pans and zooms up to 60× for ten seconds.

| | Scene-graph paths | Meshes on the GPU | Target |
|---|---|---|---|
| Frame time, p50 / p95 | 87 / 131 ms | 16.2 / 16.3 ms | 16.7 ms |
| First map frame | 2.6 s | 0.35 s | 1 s |
| Resident memory | 571 MB | 205 MB | 200 MB |
| of which the app's own (anonymous) | 76 MB | 67 MB | |
| CPU while idle | not measured | 0 | about 0 |

GTK rasterises paths on the CPU for every frame, so shapes are drawn from triangle meshes in a
`GtkGLArea` instead. Labels and dots still use the scene graph.

With every geography layer on, measured on 26 December 2026 in one session:

| | Layers off | Layers on |
|---|---|---|
| Frame time, p50 / p95 | 16.2 / 16.4 ms | 16.2 / 16.4 ms |
| Resident memory | 199 MB | 209 MB |
| of which the app's own (anonymous) | 63 MB | 72 MB |

The first map frame took 0.52 s in that session, and 0.51 s before the layers were added.

Memory is slightly over the target. About 134 MB of it is files that are shared with other programs, mostly
GTK, Mesa and fonts; counting shared pages by share, the app uses 110 to 135 MB.

Maps of earlier years, measured on 26 December 2026 in one session, with a release build from the repository
in a headless Sway session that had no desktop services. Compare the columns with each other, not with the
tables above:

| | Today | 1914 | 1938 |
|---|---|---|---|
| Frame time, p50 / p95 | 17.1 / 17.4 ms | 17.0 / 17.4 ms | 17.1 / 17.4 ms |
| First map frame | 1.8 s | 1.9 s | 2.1 s |
| Resident memory | 433 MB | 441 MB | 433 MB |

After another year is chosen, its map appears in one step within 0.17 to 0.19 s.

With subdivisions on, measured on 1 January 2027 in one headless session, with a release build from the repository.
These are ranges of two runs; the runs with the layer off and on took turns:

| | Layer off | Layer on |
|---|---|---|
| Frame time, p50 | 16.3 to 17.0 ms | 16.9 ms |
| Frame time, p95 | 17.0 to 17.4 ms | 17.4 ms |
| Resident memory | 447 MB | 465 to 473 MB |
| of which the app's own (anonymous) | 165 MB | 189 to 197 MB |

The path of `--bench-pan` stays over central Europe. At most 60 countries stay loaded, unless more are in view. The
largest one, Russia, is decoded in 3 ms. The file is read again whenever countries are loaded, because keeping its 9 MB
in memory, and not returning freed memory, made the difference about 40 MB.

The map of a game about the subdivisions of all 173 countries, measured on 1 January 2027 in the same way, in a headless
Weston session at 60 Hz. Reproduce with `ecumene --bench-units`. These are ranges of three runs; the runs with today's
map and with subdivisions took turns:

| | Today's map | All subdivisions |
|---|---|---|
| Frame time, p50 / p95 | 16.7 / 16.8 ms | 16.7 / 16.8 ms |
| Longest frame | 17 to 26 ms | 27 to 39 ms |
| From the start of loading to the map | | 0.13 s |
| Resident memory | 188 to 192 MB | 239 to 250 MB |
| of which the app's own (anonymous) | 64 to 68 MB | 115 to 126 MB |

That is in Equal Earth, the projection of the files. Others have to be computed for every point first: the map is there
after 0.6 s in Mercator, and after 0.85 to 0.93 s in Mollweide, which takes the longest.

Games about natural places, measured in the same way on 26 December 2026, with every natural place in play.
Reproduce with `ecumene --bench-game=seas`, or another group. What is asked decides what is drawn besides lakes
and rivers:

| | No game | Seas asked | Ranges asked | Lakes asked |
|---|---|---|---|---|
| Frame time, p50 / p95 | 17.2 / 17.4 ms | 17.3 / 17.4 ms | 17.3 / 17.4 ms | 17.3 / 17.4 ms |
| Resident memory | 439 MB | 444 MB | 444 MB | 438 MB |

Capitals and flags of earlier years make `history.ecu` 3.1 MB instead of 2.3 MB. Those of 1880
and 1989, and more flags of 1815, made it 7.6 MB instead of 6.3 MB on 1 January 2027. How long the menu of a game takes
after a click on Play, measured from screenshots in the same headless session on 27 December 2026, with an accuracy
of about 0.02 s:

| | Today | 1914 |
|---|---|---|
| Opened for the first time | 1.0 s | 1.3 s |
| Opened again, until it starts to appear | 0.15 to 0.18 s | 0.15 to 0.18 s |
| Opened again, until the animation ends | 0.5 to 0.7 s | 0.5 s |
