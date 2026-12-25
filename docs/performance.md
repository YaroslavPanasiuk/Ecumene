# Performance

Measured with all conflicts shown, on a release build at 1200 × 720 with an Intel UHD (Comet Lake) GPU, inside a headless Sway
session at 60 Hz. Reproduce with `ecumene --bench-pan`, which pans and zooms up to 60× for ten seconds.

| | Scene-graph paths | Meshes on the GPU | Target |
|---|---|---|---|
| Frame time, p50 / p95 | 87 / 131 ms | 16.2 / 16.3 ms | 16.7 ms |
| First map frame | 2.6 s | 0.45 s | 1 s |
| Resident memory | 571 MB | 198 MB | 200 MB |
| of which the app's own (anonymous) | 76 MB | 64 MB | |
| CPU while idle | not measured | 0 | about 0 |

GTK rasterises paths on the CPU for every frame, so shapes are drawn from triangle meshes in a
`GtkGLArea` instead. Labels and dots still use the scene graph.
