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
