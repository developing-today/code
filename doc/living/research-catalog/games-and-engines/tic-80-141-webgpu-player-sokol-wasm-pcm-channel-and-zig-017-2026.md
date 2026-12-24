# TIC-80 v1.2.0–v1.4.1 (2026): Automatic WebGPU Player, Sokol Web Layer, 7680 Hz RAM-Poked PCM & Zig 0.17 Wasm

- **Slug**: `tic-80-141-webgpu-player-sokol-wasm-pcm-channel-and-zig-017-2026`
- **Category**: Fantasy Consoles, WebAssembly Cartridge Runtimes & WebGPU Delivery
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [TIC-80 v1.4.1 RAM PCM, WebGPU Fallback & PWA Icons for ROC Arcade Starter](./tic-80-141-ram-pcm-webgpu-fallback-and-pwa-icons-for-roc-arcade-starter.md)
  - [TIC-80 & Playdate Constrained Fantasy and Handheld Arcade Contracts (2026)](./tic-80-and-playdate-constrained-fantasy-and-handheld-arcade-contracts-2026.md)
  - [TIC-80 Cart PNG Chunk & Playdate 1-Bit Design for ROC Arcade](./tic-80-cart-png-chunk-and-playdate-1bit-design-for-roc-arcade.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Across **TIC-80 `v1.2.0` → `v1.4.1`** in **2026**, the open-source fantasy computer modernized its runtime, audio hardware contract, and web delivery architecture in ways directly applicable to **ROC Arcade Catalog (`#28437`)** ([Releases · nesbox/TIC-80](https://github.com/nesbox/TIC-80/releases), [TIC-80](https://tic80.com/)). Headline platform upgrades include a **zero-config automatic WebGPU web player** (falling back transparently to WebGL), a **sokol web system layer** paired with a **4 MiB Wasm stack + guard check**, **native Metal rendering** on macOS/iOS, a **memory-mapped 7680 Hz PCM sound channel** (128 samples/frame poked straight into RAM from any language), **Zig 0.17** and **TinyGo** Wasm templates, per-game **iOS PWA home-screen cover icons**, and the pragmatic removal of **pForth** in `v1.4.0`.

## 2. Release Evolution Matrix (`v1.2.0` → `v1.4.1`)

| Version               | Runtime, Audio & Language Changes                                                                                                                                                                                                                                                    | Web, Platform & Catalog Changes                                                                                                                                                                  |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`v1.2.0`**          | **PCM sound channel** (128 samples/frame poked into RAM at **7680 Hz**, zero new API); YueScript, Lua 5.4, Python v2.1.0, Fennel 1.5.0, QuickJS, `pocketpy v2.0.4`, Nim WASM template; Byte Battle; `devmode` removed ([TIC-80 Releases](https://github.com/nesbox/TIC-80/releases)) | Host-owned pause menu (`ESC` in player always opens pause menu; studio runs return to editor/console); mobile touch controls for HTML exports; tag-driven Android/itch.io CI release pipeline    |
| **`v1.3.0`**          | **Native Metal rendering** (macOS/iOS); **TinyGo** Go template & **Zig template updated for Zig 0.17**; VQT/spectral whitening & raw FFT (`fftr`/`fftrs`); MiniScript 2 ([TIC-80 Releases](https://github.com/nesbox/TIC-80/releases))                                               | **sokol web system layer**; **4 MiB Wasm stack + overflow check**; Surf build option; fixed browser starvation & fetch-body leaks in Surf                                                        |
| **`v1.4.0`–`v1.4.1`** | Studio menu bar, line numbers, clipboard/controller polish; **pForth dropped** from release builds (Forth cartridge uploads rejected) ([TIC-80 Releases](https://github.com/nesbox/TIC-80/releases))                                                                                 | **Dual-build WebGPU / WebGL web player** (auto-switches without user toggle); **iOS Add-to-Home-Screen** per-game title & cover icon; **unique per-account cart names** (`/play/{id}` redirects) |

## 3. Trade-Offs & Failure Modes

- **Runtime Sprawl vs. Maintenance Tax**: TIC-80's `v1.4.0` decision to drop **pForth** (and reject Forth uploads on the catalog site) illustrates the long-term maintenance and security cost of shipping too many embedded interpreters inside a single player binary—a strong argument for ROC Arcade standardizing on a single **Wasm32** cartridge ABI rather than bundling per-language VMs.
- **Memory-Mapped PCM Simplicity vs. Bandwidth**: Poking 128 samples/frame directly into RAM at 7680 Hz gives every guest language (including Wasm/Zig/Roc) immediate synthesized PCM audio without expanding host ABI imports, though 7680 Hz intentionally caps high-frequency fidelity to lo-fi retro timber.
- **Host-Owned Escape Hatch**: Separating player `ESC` (pause overlay) from studio `Ctrl+R` (return to editor) prevents buggy or malicious cartridges from trapping users in fullscreen web sessions.

## 4. Concrete Relevance to `developing-today/code` (ROC Arcade Catalog `#28437` & `launchpad`)

- **Dual WebGPU / WebGL2 Static Hosting on Cloudflare**: Mirror TIC-80 `v1.4.0`'s zero-toggle web player pattern on Cloudflare Pages/R2—feature-detect `navigator.gpu` to load the WebGPU host bundle and silently fall back to WebGL2 everywhere else.
- **Per-Game PWA Manifests & Memory-Mapped Audio Ring**: Generating per-cartridge iOS/Android PWA manifests (game title + cover art icon) and exposing a fixed-size memory-mapped PCM ring buffer across the ROC Arcade Wasm ABI keeps host imports tiny while unlocking procedural Roc/Zig audio synths.

## 5. Verification & Epistemic Notes

- **Verified Facts**: TIC-80 `v1.2.0`, `v1.3.0`, `v1.4.0`, and `v1.4.1` features—including the 128-sample/frame 7680 Hz RAM-poked PCM channel, `devmode` removal & pause-menu ownership rules, Metal rendering, sokol web layer, 4M Wasm stack + check, TinyGo & Zig 0.17 templates, automatic WebGPU/WebGL web player switching, iOS home-screen game cover icons, unique per-account cartridge names with `/play/{id}` redirects, and pForth removal—are verified directly from `github.com/nesbox/TIC-80/releases`.
