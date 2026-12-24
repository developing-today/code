# Research Library Status — Lane 1 Batch `b060`

- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b060`
- **Bundle**: `research-library-lane1-b060-v1`
- **Base Commit**: `e41e760c6c08c8ce30b455db335c6fd9c7d8c4bc`
- **Completed At**: `2026-12-24`
- **Tracking**: `Refs #20785`, `Refs #28437`

## Batch Items

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `raylib-62-oct-2026-cpu-image-api-parity-cmake-and-gpu-skinning-2026` | C Game Libraries & Renderer Parity | `games-and-engines` | `r2` (complete) | `2026-12-24` | `2027-06-24` | `raylib-62-cpu-gpu-parity-and-modular-build-for-roc-arcade-starter`, `raylib-55-to-60-cpu-software-renderer-platform-memory-and-cli-config-2026`, `raylib-60-platform-memory-headless-golden-frame-testing` | `Refs #20785`, `Refs #28437` | raylib `6.2` (Oct 15, 2026; 619 funcs, +500 commits) aligns CPU `Image` drawing 1:1 with GPU `Texture`/Screen API atop `6.0`'s GPU skinning & CLI `-DSUPPORT_*=0` feature stripping | Measure stripped Wasm size & CPU-vs-GPU pixel-diff tolerance |
| `gb-studio-433-dec-2026-tilemap-debugger-eject-web-template-and-music-tracker-2026` | Retro Cartridge Tools & Web Export | `games-and-engines` | `r2` (complete) | `2026-12-24` | `2027-06-24` | `gb-studio-433-eject-web-template-and-debugger-for-roc-arcade-starter`, `gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026`, `starter-gb-studio-432-gbvm-constraints-and-web-music-tracker-patterns-for-roc-arcade-2026` | `Refs #20785`, `Refs #28437` | GB Studio `v4.3.3` (Dec 2026) adds live background/overlay tilemap debugger, "Eject Web Template", and web template plugins atop `4.3.x` music tracker dead-subpattern stripping | Design composable web-template plugin hooks for ROC Arcade portal |
| `pyxel-30-to-late-2026-pyodide-314-cube-3d-glb-validation-and-wasm-wheels-2026-refresh` | Fantasy Engines & Wasm Runtimes | `games-and-engines` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `pyxel-30-mobile-gamepad-and-glb-validation-for-roc-arcade-starter`, `pyxel-25-to-308-2025-2026-rust-core-cube-3d-wasm-simd128-headless-and-mml-2026`, `pyxel-30-headless-mode-app2html-and-cube-3d-lessons-for-roc-arcade-starter` | `Refs #20785`, `Refs #28437` | Pyxel `3.0`–late 2026 adds Pyxel Cube 3D + strict GLB vertex-count validation, Pyodide `314.0.8` / Python `3.15.2` / Rust `nightly-2026-11-19`, PCM encoder-delay trimming, and improved mobile virtual gamepad touch/diagonals | Prototype mobile virtual D-pad & PCM loop trimmer for ROC Arcade |
| `raylib-62-cpu-gpu-parity-and-modular-build-for-roc-arcade-starter` | ROC Arcade Host & Headless CI | `games-and-engines` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `raylib-62-oct-2026-cpu-image-api-parity-cmake-and-gpu-skinning-2026`, `raylib-60-platform-memory-headless-golden-frame-testing` | `Refs #20785`, `Refs #28437` | Starter spec for stripped raylib `6.2` host with CPU `Image` CI golden-frame tests | Pending stripped Wasm size & pixel-diff benchmark |
| `gb-studio-433-eject-web-template-and-debugger-for-roc-arcade-starter` | ROC Arcade Web Packaging & UX | `games-and-engines` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `gb-studio-433-dec-2026-tilemap-debugger-eject-web-template-and-music-tracker-2026`, `gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026` | `Refs #20785`, `Refs #28437` | Starter spec for composable web-template plugins + live tilemap inspector in ROC Arcade | Pending plugin hook schema & debugger overlay spike |
| `pyxel-30-mobile-gamepad-and-glb-validation-for-roc-arcade-starter` | ROC Arcade Mobile UX & Assets | `games-and-engines` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `pyxel-30-to-late-2026-pyodide-314-cube-3d-glb-validation-and-wasm-wheels-2026-refresh`, `pyxel-30-headless-mode-app2html-and-cube-3d-lessons-for-roc-arcade-starter` | `Refs #20785`, `Refs #28437` | Starter spec for mobile virtual D-pad ergonomics + PCM encoder-delay trimming | Pending Android Chrome / iOS Safari touch-latency test |

## Newly Queued Next-Batch Candidates (Lane 1)

1. `retroarch-1222-vcrt-slang-shaders-and-hdr-crt-emulation-2026` — RetroArch `1.22.2` Slang shader pipeline and Virtual Cathode Ray Tube (VCRT) HDR simulation.
2. `picocad-2-mar-2026-and-low-poly-fantasy-3d-asset-pipelines-2026` — `picoCAD 2` (Mar 2026) low-poly animation tools & OBJ/MTL asset workflows for fantasy-console 3D.
3. `firefly-zero-zig-sdk-and-multi-language-wasm-cartridge-abi-2026` — Firefly Zero's Zig SDK alongside Rust/Go for constrained Wasm handheld cartridges.
4. `ebitengine-v2x-2026-go-2d-retro-engines-and-wasm-mobile-export-2026` — Ebitengine's 2026 2D retro/fantasy ecosystem and single-binary Wasm/Android export tradeoffs.
