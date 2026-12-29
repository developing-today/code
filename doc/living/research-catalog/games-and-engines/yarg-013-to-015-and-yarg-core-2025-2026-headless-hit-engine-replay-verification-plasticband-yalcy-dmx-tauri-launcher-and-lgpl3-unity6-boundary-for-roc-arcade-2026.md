# YARG (`v0.13.2` → `v0.15.0`) & `YARG.Core` (2025–2026): Headless Rhythm Hit Engine, Replay Verification, `PlasticBand`, `YALCY` DMX Lighting, Tauri Launcher, and LGPL-3.0 / Unity 6 Boundaries for ROC Arcade

- **Status**: Living Research Reference (Lane 1 — Games & Engines)
- **Last Verified**: 2026-12-26
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Batch**: `research-library-lane1-b106-v1`
- **Scope**: **YARG** (Yet Another Rhythm Game, `v0.13.2` → `v0.15.0` Stable / `b4445` Nightly) and its decoupled headless engine **`YARG.Core`**, `PlasticBand` peripheral abstraction, **`YALCY`** real-world stage lighting controller (Stage Kit / DMX / Philips Hue), Rust+Tauri **`YARC-Launcher`**, and Unity 6 + LGPL-3.0 / custom license boundaries compared against `osu!lazer` and `ITGmania` for the ROC Arcade Catalog (`#28437`).

## 1. Executive Summary & Ecosystem Overview

Started in October 2022 by `EliteAsian` as an open-source successor to plastic-instrument rhythm games (5-fret guitar, plastic and MIDI e-kit drums, vocals, pro-keys, and pro-guitar), **YARG** ([YARC-Official/YARG](https://github.com/YARC-Official/YARG)) reached **`v0.15.0` (Stable)** and `b4445` (Nightly) by late 2026 following `v0.13.2` (December 24, 2025) ([YARG Wiki](https://wiki.yarg.in/wiki/Yet_Another_Rhythm_Game); [YARG Releases](https://github.com/YARC-Official/YARG/releases)), with daily commit activity across its core repositories ([YARC-Official](https://github.com/YARC-Official)).

For **ROC Arcade (`#28437`)**, YARG is an illuminating case study in **splitting a deterministic, testable headless game core from a heavyweight host renderer**, paired with cabinet-grade peripheral I/O:

1. **Clean Headless Core Separation (`YARG.Core`)**: In July 2023, YARC split YARG into two repositories — [`YARG.Core`](https://github.com/YARC-Official/YARG.Core) (pure C# hit engine, song scanner, `.mid` via `DryWetMidi`, `.chart` via BSD-3-Clause `Moonscraper`, serialization, and **deterministic replay verification** with `NUnit` unit tests) and [`YARG`](https://github.com/YARC-Official/YARG) (Unity `6000.3.5f2` renderer, Git LFS art assets, and Blender model import).
2. **Arcade Hardware & Real-World Lighting (`PlasticBand` + `YALCY`)**: YARG abstracts exotic plastic-instrument HID/MIDI hardware (`PlasticBand` reference; Linux requires `libhidapi-hidraw0` and `libudev1`) and introduces **`YALCY` (Yet Another Lighting Control for YARG)** (LGPL-3.0) to drive Rock Band Stage Kits, DMX512 rigs, and Philips Hue bulbs directly from game cues ([YARC Wiki](https://wiki.yarg.in/wiki/Yet_Another_Rhythm_Company)).
3. **Decoupled Content & Distribution (`YARC-Launcher` + `releases.yarg.in`)**: Distribution runs through a Rust + **Tauri** + TypeScript launcher (`YARC-Launcher`) fetching Stable/Nightly builds (`YARG-BleedingEdge`), metadata (`releases.yarg.in`, MIT), venues (`Venue-Releases`), and official charts (`Official-Setlist-Public`) independently of the game binary.

## 2. Architecture & Design Trade-Offs

### 2.1 `YARG.Core` vs. Unity 6 Shell

- **Headless Determinism & Replay Verification**: Isolating the hit-window math, chart parsers (`.mid` and `.chart` per `GuitarGame_ChartFormats`), and replay verifier inside `YARG.Core` lets YARC run automated `NUnit` regression tests and verify submitted replays without booting Unity or a GPU. This mirrors ROC Arcade's pure-Roc cartridge core + host-shell contract, where score/replay verification runs headlessly in CI or on a server.
- **Unity `6000.3.5f2` + Blender + Git LFS Build Weight**: Building the `YARG` frontend from source requires Unity Hub (with a Unity account/personal license), Unity `6000.3.5f2`, the .NET SDK, Blender installed locally even if not editing models, Git LFS asset checkout, and submodule sync ([YARG README](https://github.com/YARC-Official/YARG)). That toolchain is fundamentally incompatible with hermetic Nix builds, lightweight browser/Wasm cartridges, or zero-account CI.

### 2.2 Peripheral Input (`hidapi`/`libudev`) & Cabinet Lighting (`YALCY`)

- **Controller Pipeline**: Rhythm cabinets and plastic instruments (Xbox 360/One, PS3/PS4/PS5 guitars, MIDI e-drums) rarely map cleanly to standard XInput/SDL gamepads. YARG relies on `PlasticBand`'s device descriptors plus raw `hidapi` / `libudev` access on Linux.
- **Lighting Output (`YALCY`)**: Separating stage lighting (DMX, Stage Kit, Hue) into its own LGPL-3.0 service/library avoids coupling hardware protocols into the hit engine, letting lighting consumers subscribe to semantic song/combo events rather than frame-level rendering state — a clean pattern for ROC Arcade's future cabinet I/O / LED / Zaparoo NFC hooks.

### 2.3 Failure Modes & License Boundaries

- **Mixed License Surface**:
  - `YARG`, `YARG.Core`, and `YALCY` are **LGPL-3.0** (with BSD-3-Clause `Moonscraper` vendored in `YARG.Core`).
  - `YARC-Launcher` is under a custom **`YARG License v1.0`** (not OSI-standard MIT/Apache-2.0/LGPL).
  - `releases.yarg.in` is **MIT**.
  - **Rule for `developing-today/code`**: Treat YARG strictly as an **architectural and format reference**; never copy LGPL-3.0 or `YARG License v1.0` source code into MIT/Apache-2.0 ROC Arcade hosts or cartridges.
- **Cross-Platform / Wasm / Android Implications**: While `YARG.Core` is portable .NET C#, the Unity 6 shell + raw `hidapi`/`libudev` peripheral stack targets desktop Windows/macOS/Linux cabinets rather than zero-install Wasm or Android phones.

## 3. Comparison Matrix: Open-Source Rhythm Arcade Engines (Late 2026)

| Engine (Late-2026 State)         | Core / Renderer Architecture                                             | License Boundary                                                        | Input & Cabinet Hardware                                                       | Replay / Score Verification                                    | Key Lesson for ROC Arcade (`#28437`)                                                            |
| :------------------------------- | :----------------------------------------------------------------------- | :---------------------------------------------------------------------- | :----------------------------------------------------------------------------- | :------------------------------------------------------------- | :---------------------------------------------------------------------------------------------- |
| **YARG `v0.15.0` + `YARG.Core`** | Decoupled C# `YARG.Core` + Unity `6000.3.5f2` shell                      | LGPL-3.0 (core/game/YALCY), custom `YARG License v1.0` (Tauri launcher) | `PlasticBand` (`hidapi`/`libudev`), MIDI e-kits, **`YALCY`** DMX/Hue/Stage Kit | Built-in headless replay verification in `YARG.Core` + `NUnit` | Separate pure headless hit/replay core from renderer; emit semantic events for cabinet lighting |
| **`osu!lazer` (`2026.1222.0`)**  | .NET 10 + `osu!framework` (SDL3, 4-thread pipeline, custom ruleset DLLs) | MIT (`osu!`/`osu!framework`), proprietary **BASS** audio lib boundary   | High-rate polling, VRR, tablet/keyboard/touch, Android + desktop               | Online score submission + ruleset-level replay playback        | Dedicated input/audio/update/draw threads & pluggable ruleset ABI                               |
| **`ITGmania` `1.0`–`1.3`**       | Monolithic C++ StepMania fork (WASAPI / OpenGL)                          | **GPLv3**                                                               | `hidapi` arcade pad lights, `SyncBias`, dance cabinet I/O                      | `StepParity` analysis & Groovestats online scoring             | Sub-millisecond audio calibration (`SyncBias`) & cabinet light-driver ergonomics                |

## 4. Concrete Recommendations for ROC Arcade (`#28437`)

1. **Adopt `YARG.Core`'s Headless Replay Verifier Pattern**: Structure every ROC Arcade rhythm/action cartridge so its pure Roc core accepts a deterministic timestamped input log and emits a verifiable score/state digest headlessly — enabling `NUnit`-style CI regression suites and tamper-evident leaderboards without a GPU or host shell.
2. **Semantic Cabinet Event Bus (Inspired by `YALCY`)**: Rather than exposing raw DMX or `hidapi` calls to cartridges, have ROC Arcade cartridges emit typed high-level visual/haptic cues (`ComboTier`, `BeatPulse`, `FailureFlash`) that the host shell can optionally bridge to cabinet LEDs, DMX, or NFC/Zaparoo hardware.
3. **Lightweight Launcher & Manifest Separation**: Follow YARG's `releases.yarg.in` + `YARC-Launcher` split (decoupling static release/setlist manifests from the native launcher) using `developing-today/code`'s existing Nix/Cloudflare/Iroh-Blobs pipelines without Unity or proprietary launcher licenses.

## 5. Related Catalog Entries (Verified Siblings)

- [`osu!lazer` & `osu!framework` (2025–2026): .NET 10, SDL3, VRR, 4-Thread Pipeline, Custom Ruleset DLLs, Realm, and BASS License Boundary](./osu-lazer-and-osu-framework-2025-2026-dotnet10-sdl3-vrr-4-thread-pipeline-custom-ruleset-dlls-realm-and-bass-license-boundary-for-roc-arcade-2026.md)
- [`ITGmania` 1.0–1.3 (2025–2026): GPLv3 StepMania Rhythm Arcade Engine, `Pack.ini`, `SyncBias`, WASAPI, `hidapi` Lights, and `StepParity`](./itgmania-10-to-13-2025-2026-gplv3-stepmania-rhythm-arcade-engine-pack-ini-syncbias-wasapi-hidapi-lights-and-stepparity-for-roc-arcade-2026.md)
- [Zero-Internal-Lag Input Pipeline and Preemptive Frames for ROC Arcade](./zero-internal-lag-input-pipeline-and-preemptive-frames-for-roc-arcade.md)
- [SDL3 3.4 (2026): `SDL_GPU` API, App Callbacks, Vulkan/D3D12/Metal, and Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
- [Zaparoo Core v2.2.5: Stateful NFC Tokens, ZapScript, and Handhelds](./zaparoo-core-v225-stateful-nfc-tokens-zapscript-and-handhelds-2026.md)
- [Visual Pinball X (VPX) 10.8–10.9-rc4 (2025–2026): BGFX Vulkan/Metal, Bundled PinMAME Plugins, Tournament Verification, and GPLv3 Boundary](./visual-pinball-x-vpx-108-to-109-rc4-2025-2026-bgfx-vulkan-metal-bundled-pinmame-plugins-vpz-hot-reload-tournament-verification-and-gplv3-boundary-for-roc-arcade-2026.md)

## 6. Primary Sources (Verified 2026-12-26)

| Source                                 | Verified Details                                                                                                                   | URL                                                                                   |
| :------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------ |
| `YARC-Official/YARG` Repository        | Unity `6000.3.5f2`, Blender, Git LFS, Linux `libhidapi-hidraw0`/`libudev1`, LGPL-3.0                                               | https://github.com/YARC-Official/YARG                                                 |
| `YARC-Official/YARG` Releases          | `v0.13.2` (Dec 24, 2025) & YARC Launcher release distribution                                                                      | https://github.com/YARC-Official/YARG/releases                                        |
| `YARC-Official/YARG.Core` Repository   | Headless C# engine, chart parser (`DryWetMidi`, BSD-3-Clause `Moonscraper`), replay verification, `PlasticBand`, `NUnit`, LGPL-3.0 | https://github.com/YARC-Official/YARG.Core                                            |
| `YARC-Official` Organization & Repos   | `YARC-Launcher` (Rust+Tauri+TS), `YALCY` (LGPL-3.0), `YARG-BleedingEdge`, `releases.yarg.in` (MIT), `Official-Setlist-Public`      | https://github.com/YARC-Official , https://github.com/orgs/YARC-Official/repositories |
| YARG Wiki — Yet Another Rhythm Game    | `v0.15.0` (Stable) / `b4445` (Nightly), project history, Jul 4, 2023 `YARG.Core` split                                             | https://wiki.yarg.in/wiki/Yet_Another_Rhythm_Game                                     |
| YARG Wiki — Yet Another Rhythm Company | `YARG License v1.0` for YARC Launcher, `YALCY` Stage Kit / DMX / Philips Hue scope                                                 | https://wiki.yarg.in/wiki/Yet_Another_Rhythm_Company                                  |
