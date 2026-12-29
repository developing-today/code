# PSXRecomp, WebAssembly-First Static Recompilation (RepsiMan) & PS2Recomp (2026)

- **Slug**: `psxrecomp-and-wasm-first-static-recompilation-repsiman-and-ps2recomp-2026`
- **Category**: Retro Preservation, AOT Recompilation & Wasm Runtimes
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Wasm-First PWA Cartridge Delivery from RepsiMan for ROC Arcade Starter](./wasm-first-pwa-cartridge-delivery-from-repsiman-for-roc-arcade-starter.md)
  - [Static Binary Recompilation: N64Recomp, XenonRecomp, ReXGlue & Arcade AOT Ports (2026)](./static-binary-recompilation-n64recomp-xenonrecomp-and-arcade-aot-2026.md)
  - [DuckStation 2024–2026 PSX PGXP, Multi-Arch JIT & Licensing](./duckstation-2024-2026-psx-pgxp-multiarch-jit-runahead-and-polyform-cc-licensing-quackstation-fork-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

In **July–December 2026**, static binary recompilation crossed two major thresholds: extending into the **PlayStation 1 (`MIPS R3000A`)** and **PlayStation 2 (`PS2Recomp`)**, and proving **WebAssembly/PWA-first distribution** ([Held Games PS1 Recomp 2026](https://heldgames.com/guides/ps1-recompilation-explained), [Held Games Multi-System Recomp Index Dec 2026](https://heldgames.com/guides/recompiled-games-list)). In **July 2026**, _Pepsiman Recompiled_ ([`FermataRest/RepsiMan`](https://github.com/FermataRest/RepsiMan)) shipped as the first **WebAssembly-first** static recompilation built on **`PSXRecomp`**, making the browser/PWA tab the primary target (60 FPS, widescreen, corrected textures, persistent saves, zero emulator JIT). By **December 13, 2026**, PS1 static recompilation expanded to at least seven playable ports—including a single multi-game `PSXRecomp` app for the _Spyro_ trilogy, _Destruction Derby 2_, and two _Symphony of the Night_ ports—while **`PS2Recomp`** (Oct–Dec 2026) and Android builds joined a cross-console scene exceeding 170 native fan ports ([Held Games Index Dec 2026](https://heldgames.com/guides/recompiled-games-list)).

## 2. Architecture & Wasm-First Execution Model

- **`PSXRecomp` Pipeline (MIPS R3000A -> C -> Wasm / Native)**:
  - Mechanically translates PlayStation 1 MIPS R3000A machine code into portable C ahead of time and links it against a PS1 hardware runtime implementing GPU, SPU audio, and controller I/O ([Held Games PS1 Recomp](https://heldgames.com/guides/ps1-recompilation-explained)).
  - Because the lifted C code needs **no runtime JIT or `W^X` executable memory**, Emscripten/Clang compiles the entire game logic directly into a **WebAssembly PWA** (`RepsiMan` v1.0) that runs at 60 FPS inside any desktop or mobile browser without installing a native emulator ([FermataRest/RepsiMan](https://github.com/FermataRest/RepsiMan)).
- **User-Supplied Clean-Room Asset Contract**: Every reputable PS1/PS2 recompilation project distributes **only translated runtime/engine code** and zero copyrighted game assets, verifying a user's legally owned disc image on first load or during a local build step.
- **Late-2026 Multi-System Expansion (`PS2Recomp` & Handheld/Android Targets)**: Between October and December 2026, `PS2Recomp` produced native ports such as _Need for Speed: Hot Pursuit 2_ running on low-cost Linux handhelds, while the broader cross-system recompilation catalog reached 176 builds (25 with Android APKs, including _Street Fighter III: 3rd Strike_ and _Panzer Dragoon Orta_) ([Held Games Index Dec 2026](https://heldgames.com/guides/recompiled-games-list)).

## 3. Trade-Offs, Failure Modes & Limitations

- **Per-Game Complexity Scaling**: Structurally compact PS1 titles (_Pepsiman_) lift cleanly, whereas massive multi-overlay RPGs/cinematics (_Final Fantasy VII_, _Metal Gear Solid_) still lack complete ports as of December 2026 because complex overlay loading, CD-ROM streaming, and custom GPU tricks require per-game runtime shims ([Held Games PS1 Recomp](https://heldgames.com/guides/ps1-recompilation-explained)).
- **First-Build Compute Cost**: User-side local recompilation launchers (recompiling from a user's decrypted dump on-device) can take **30+ minutes on a Steam Deck** for heavier 3D titles ([Held Games Index Dec 2026](https://heldgames.com/guides/recompiled-games-list)).
- **GPU Precision & Enhancement Divergence**: Replacing original PS1 fixed-point affine rasterization with modern corrected-perspective/widescreen renderers eliminates polygon wobble but can expose off-screen culling artifacts unless projection matrices are patched per game.

## 4. Cross-Platform, Wasm & Android Implications

- **Browser/PWA as Primary Release**: `RepsiMan` demonstrates that a **browser/PWA Wasm build** can be the _primary_ distribution tier—not an afterthought—providing instant zero-install play, offline caching, and persistent browser storage across Windows, macOS, Linux, Android, and iOS.
- **Low-Power Handhelds & Android**: Eliminating dynamic recompilation overhead unlocks locked 60 FPS on cheap ARM Linux handhelds and Android phones without thermal throttling.

## 5. Concrete Relevance to `developing-today/code` (ROC Arcade `#28437`)

- **PWA-First ROC Arcade Distribution**: Making the **Wasm32 PWA** a first-class primary release target (matching `RepsiMan`'s browser-first posture) lets every ROC Arcade game run instantly from `id` or Cloudflare Pages with offline service-worker caching and persistent IndexedDB saves.
- **Optional QoL Overlay Layer**: `RepsiMan`'s separation between pure original game logic and an optional quality-of-life wrapper (widescreen, save slots, frame pacing) maps cleanly onto ROC Arcade's strict split between pure cartridge logic and host shell features.

## 6. Verification & Epistemic Notes

- **Verified Facts**: July 2026 _Pepsiman Recompiled_ (`FermataRest/RepsiMan`) WebAssembly-first/PWA primary release via `PSXRecomp`, Dec 9–13 2026 expansion (_Spyro_ trilogy multi-game app, _Destruction Derby 2_, two _Symphony of the Night_ ports), `PS2Recomp` Oct–Dec 2026 emergence, and Dec 21 2026 cross-system index counts (176 builds, 25 Android) are verified from GitHub and Held Games' December 2026 tracking guides.
