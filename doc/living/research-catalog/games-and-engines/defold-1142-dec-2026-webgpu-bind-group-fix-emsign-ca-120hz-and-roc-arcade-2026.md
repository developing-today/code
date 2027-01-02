# Defold 1.14.2 (Dec 2026): WebGPU Bind-Group Fix, emSign CA Removal, 120 Hz iOS, and LÖVE 12.0 / RetroArch Companion Check

- **Date:** 2027-01-01
- **Lane:** Research Library Lane 1 — Games & Engines (`research-library-lane1-b241-v1`)
- **Tracking:** Refs #20785 (ROC Arcade Catalog `#28437`)
- **Scope:** Defold `1.14.2` release (`2026-12-10`), companion milestone refresh on LÖVE `12.0` and RetroArch `v1.22.2` / Dec 22 dev snapshot, and MAME Dec 16 AI PR policy note.

## 1. Defold 1.14.2 Release Highlights (2026-12-10)

Defold `1.14.2` shipped on December 10, 2026 ([Defold 1.14.2 blog](https://defold.com/2026/12/10/Defold-1-14-2/), [Defold 1.14.2 release notes](https://forum.defold.com/t/defold-1-14-2-has-been-released/83657)) with two high-impact runtime fixes alongside rendering, animation, physics, and tooling updates relevant to ROC Arcade HTML5/WebGPU and mobile builds.

### Reliability & Security Fixes

- **WebGPU bind-group cache growth & cleanup (`FIX: #13200`)** — Resolves unbounded growth and missing cleanup in the WebGPU bind-group cache ([Defold 1.14.2 release notes](https://forum.defold.com/t/defold-1-14-2-has-been-released/83657)). For long-running arcade cabinet attract loops or multi-cartridge HTML5/WebGPU shells, this directly reduces browser GPU memory creep across scene transitions and material swaps.
- **Built-in CA bundle refresh (`FIX: #13730`)** — Updates the bundled `cacert.pem` to the November 5, 2026 Mozilla CA bundle from curl, dropping trust for three emSign root certificates removed upstream ([Defold 1.14.2 release notes](https://forum.defold.com/t/defold-1-14-2-has-been-released/83657)). Any Defold game calling external HTTPS leaderboards, patch manifests, or asset servers signed under deprecated emSign chains must verify TLS compatibility before upgrading.

### Engine, Rendering & Platform Features

- **120 Hz on iPhone and iPad** — Enabled via `Use High Refresh Rate` in the iOS section of `game.project` paired with `Display → Update Frequency = 0` ([Defold 1.14.2 blog](https://defold.com/2026/12/10/Defold-1-14-2/)).
- **Faster model loading & shared geometry buffers** — GPU vertex data is now prepared at build time, allowing models with differing materials to share underlying geometry buffers ([Defold 1.14.2 blog](https://defold.com/2026/12/10/Defold-1-14-2/)).
- **Layered skeletal animations** — Adds `model.animation_layer()` for compositing skeletal animation layers ([Defold 1.14.2 blog](https://defold.com/2026/12/10/Defold-1-14-2/)).
- **Text on arcs & Bézier curves, vector fonts** — Support for curved text layout and vector fonts with large character sets ([Defold 1.14.2 blog](https://defold.com/2026/12/10/Defold-1-14-2/)).
- **Multithreaded 2D physics, Archive Manifests, HDR textures** — Expands CPU utilization for physics-heavy cabinets and tightens asset packaging / desktop graphics defaults ([Defold 1.14.2 blog](https://defold.com/2026/12/10/Defold-1-14-2/)).
- **Editor & HTML5 updates** — Scene View now surfaces shader compile/link errors directly in the Console, adds an axis-aligned 3D grid gizmo, and includes incremental HTML5 updates ([Defold 1.14.2 blog](https://defold.com/2026/12/10/Defold-1-14-2/)).

## 2. Companion Ecosystem Check (Late Dec 2026)

- **LÖVE 12.0 milestone:** Currently **90% complete** ([LÖVE 12.0 milestone](https://github.com/love2d/love/milestone/1)). Notable open items include `#1021` (glyph coordinates), `#1942` (RTL text), `#2060` (`t.window.resizble = false` on Android), `#2198` (Box2D `2.4.2`), `#2264` (`setMode()` DPI scale), `#2155` (Windows zoom), `#2380` (`DistanceJoint` always rigid), and `#2389` (iOS 27.3 crash).
- **RetroArch:** Latest stable release remains **`v1.22.2`** (Nov 20, 2025) ([RetroBezel RetroArch tracker](https://retrobezel.com/retro-news/emulators/retroarch/)); downstream Arch-R build `20261222.5` (Dec 22, 2026) pulled the Dec 22 RetroArch dev snapshot for two crash fixes ([Arch-R blog](https://arch-r.io/blog/new-retroarch)).
- **MAME AI PR policy (Dec 16, 2026):** MAME permits AI-assisted code/debugging and traditional machine translation (e.g., Google Translate), while disallowing LLM-drafted or LLM-translated pull request descriptions ([MAMEdev](https://www.mamedev.org/)). Relevant governance baseline if ROC Arcade references or contributes upstream emulation drivers.

## 3. ROC Arcade Implications & Actionable Ideas

1. **WebGPU soak-test gate:** Add a scene-cycling / material-swap soak test on Defold `1.14.2` WebGPU builds to verify `#13200` holds GPU memory flat during extended arcade attract loops.
2. **TLS CA audit before shipping:** Verify any external scoreboard/manifest endpoints used by Defold `1.14.2` targets do not depend on the three removed emSign root certificates (`#13730`).
3. **Archive Manifests + build-time vertex sharing:** Benchmark bundle size and cold-load latency under the existing 106 MB WASM budget (see sibling notes below).
4. **Upstream governance note:** Mirror MAME's clear boundary if ROC Arcade codifies contributor guidelines for AI-assisted patches vs. human-authored PR descriptions.

## 4. Related Research Catalog Notes

- [defold-106mb-wasm-budget-and-engine-throttle-for-roc-arcade.md](defold-106mb-wasm-budget-and-engine-throttle-for-roc-arcade.md)
- [defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md](defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md)
- [defold-113-to-114-and-love-12-late-2026-refresh.md](defold-113-to-114-and-love-12-late-2026-refresh.md)
- [defold-114-editor-http-apis-and-generational-handles-for-roc-arcade.md](defold-114-editor-http-apis-and-generational-handles-for-roc-arcade.md)
- [love-12-dec-2026-macos-12-sdl3-and-defold-fmod-wasm-pthread-refresh-2026.md](love-12-dec-2026-macos-12-sdl3-and-defold-fmod-wasm-pthread-refresh-2026.md)
- [retroarch-1222-vcrt-slang-shaders-and-hdr-crt-emulation-2026.md](retroarch-1222-vcrt-slang-shaders-and-hdr-crt-emulation-2026.md)
