# Late-Dec 2026 Emulation & Bevy Tooling Delta: HBMAME `0.289.8` Native macOS Metal Build, RetroArch Metal 3D Cores, and N2 Bevy Editor `0.1.4` Alpha

- **Lane:** Research Library Lane 1 — Games & Engines (`research-library-lane1-b235-v1`)
- **Program / Epic:** ROC Arcade Catalog (`#28437`) / `Refs #20785`
- **Snapshot Date:** 2027-01-01
- **Scope:** Additive entry covering three late-December 2026 releases absent from prior `games-and-engines/` notes: (1) **HBMAME `0.289.8`** native SDL-free macOS build (Dec 26, 2026), (2) **RetroArch's late-2026 native Metal 3D core wave & Apple Silicon emulation ecosystem** (Dec 25–28, 2026), and (3) **N2 Bevy Editor `0.1.4` Alpha** (Dec 21, 2026) Starter 2D, audio bus mixing, and live-vs-scene change inspection.

## Related Catalog Entries

- [`mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md`](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
- [`mamester-2026-hybrid-hps-software-mame-on-mister-fpga-ddr3-scan-adapter-native-geometry-cyclone-drz80-and-roc-arcade-cabinet-lessons-2026.md`](./mamester-2026-hybrid-hps-software-mame-on-mister-fpga-ddr3-scan-adapter-native-geometry-cyclone-drz80-and-roc-arcade-cabinet-lessons-2026.md)
- [`bevy-020-2d-feature-collection-and-subsecond-hotpatch-for-roc-host.md`](./bevy-020-2d-feature-collection-and-subsecond-hotpatch-for-roc-host.md)
- [`bevy-020-2d-feature-collection-vs-sdl3-for-roc-arcade.md`](./bevy-020-2d-feature-collection-vs-sdl3-for-roc-arcade.md)
- [`wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md`](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)
- [`lightyear-028-to-031-bevy-020-replicon-deterministic-late-join-aeronet-webtransport-and-jsonl-desync-tracing-vs-ggrs-for-roc-arcade-2026.md`](./lightyear-028-to-031-bevy-020-replicon-deterministic-late-join-aeronet-webtransport-and-jsonl-desync-tracing-vs-ggrs-for-roc-arcade-2026.md)

## Executive Summary

Late December 2026 brought two distinct milestones for arcade preservation and Rust-based 2D game tooling:

1. **SDL-free native Metal/CoreAudio arcade builds on Apple Silicon:** On Dec 26, 2026, **HBMAME `0.289.8`** shipped its first macOS build compiled _without SDL_—using native macOS window/fullscreen handling, **Metal**, **CoreAudio**, and Apple's controller framework alongside revamped **BGFX vector presets** from current MAME development (signed and notarized). Two days later, late-2026 RetroArch prerelease activity highlighted **native Metal** bring-up across six major 3D cores (`ParaLLEl N64`, `parallel-gx1`, `parallel-psx`, `BeetlePSX HW`, `SwanStation`, and the `parallel` Dreamcast core).
2. **N2 Bevy Editor `0.1.4` Alpha (Dec 21, 2026):** Following its Dec 17 `0.1.3` native Linux & shared Behaviors update, N2 `0.1.4` (Steam build `27559455`) added an offline-ready **Starter 2D** template, named **audio bus mixing** with non-restarting mute/unmute, and **live-vs-saved Scene diffing** in the runtime Inspector.

## HBMAME `0.289.8` (Dec 26, 2026) — Native macOS vs SDL3 Trade-Offs

HBMAME (Homebrew MAME) tracks arcade homebrew, hacks, and oddities around classic arcade hardware alongside upstream MAME (`0.289.x` lineage). Per the Dec 26, 2026 release report on [MAME on Modern Macs](https://mameonmacs.blogspot.com/2026/12/?m=0):

| Aspect              | HBMAME `0.289.8` Native App                                                                                            | HBMAME `0.289.8` Homebrew Bottle                         | Prior `0.289.4` (Oct 28, 2026)                       |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------- | ---------------------------------------------------- |
| Windowing & Audio   | Native macOS window/fullscreen + CoreAudio (no SDL)                                                                    | SDL build (`brew upgrade hbmame`)                        | Bundled SDL3 universal app                           |
| Graphics / Shaders  | Metal + revamped BGFX vector presets                                                                                   | SDL + BGFX                                               | BGFX (`crt-geom`)                                    |
| Fullscreen UX       | Instant fullscreen switch (no macOS Space animation)                                                                   | Standard SDL behavior                                    | Required windowed UI + fullscreen game for Game Mode |
| Controller Input    | Native macOS controllers out of the box; `macjoy` Joystick Input Provider in Tab menu for other USB pads/arcade sticks | SDL3 controller layer                                    | SDL3                                                 |
| Signing / Packaging | Code-signed & notarized standalone `.app`                                                                              | Apple Silicon Homebrew tap (`estefan3112/hbmame/hbmame`) | Code-signed & notarized universal pkg                |
| Observed Trade-Off  | BGFX shader path can be _somewhat slower_ than SDL on demanding games (negligible on classic arcade titles)            | Keeps SDL shader performance                             | Older BGFX vector presets                            |

**Community-report caveat:** These performance and controller observations come from the maintainer's macOS packaging blog (community source, not controlled benchmark suites).

## Late-Dec 2026 Apple Silicon Emulation Ecosystem Context

From the same [Dec 25–28, 2026 macOS emulation roundup](https://mameonmacs.blogspot.com/2026/12/?m=0) (reported as community observations):

- **RetroArch native Metal 3D cores:** Six major 3D cores were reported in early builds with true Metal backends: `ParaLLEl N64`, `parallel-gx1` (GameCube/Wii), `parallel-psx` (PS2), `BeetlePSX HW`, `SwanStation` (PSX), and the `parallel` Dreamcast core.
- **ARMSX2 (PS2):** Native macOS/iOS Apple Silicon PS2 emulator; Dec 25, 2026 nightly GitHub Actions builds added RetroAchievements (Hardcore mode noted working on iOS, still missing on macOS).
- **Frontends & Server-Streamed Libraries:** `DJCJ Arcade` (macOS frontend for MAME, HBMAME, RetroArch), `Attract-Mode Plus` (MoltenVK macOS rendering merged into upcoming `4.x`), and `OpenEmu-Silicon` (`github.com/nickybmon/OpenEmu-Silicon`, code-signed fork bundling MAME `0.250` core). Self-hosted library servers `RomM` and `RomP` were also flagged for follow-up research.
- **Source-reported downstream variant (unverified binary):** [Spesoft Arcade Emulator `0.289.1`](https://www.spesoft.com/news/it-may-just-be-the-dream-mame-version-2026-12-26-1e9ca107/) (Dec 26, 2026, Windows x64 fork of MAME `0.289`) advertises optional 2D AI upscaling (up to 6x on NVIDIA GPUs), adaptive 3D internal resolution up to 4x, and per-game monochrome vector color/glow profiles. Treat vendor claims as unverified until independently benchmarked.

## N2 Bevy Editor `0.1.4` Alpha (Dec 21, 2026)

From the [SteamDB patch notes for build `27559455`](https://steamdb.info/patchnotes/27559455/) (Dec 21, 2026; preceded by `0.1.3` Alpha on Dec 17, 2026, which added native Linux support and shared Behaviors; Windows & Linux 64-bit depots):

- **Offline-ready `Starter 2D` template:** `New project… → Starter 2D` scaffolds camera, sprite, and update schedule with zero network dependency.
- **Named audio bus mixing:** Group clips under shared bus names (e.g., `Weather`, `Music`), adjust gain via `Set Audio Bus Mix` from running systems (e.g., `Gain = 0.5`), and **mute/unmute without restarting clips** (muted buses continue advancing silently in phase).
- **Live-vs-saved Scene diffing:** The `Changes` panel expands documents to compare saved vs. current values at entity/component granularity. The runtime Inspector compares live values against Scene values (including unsaved edits) and provides `Review scene change` to preview committing tweaks back into the Scene asset.
- **Tool discovery (`Find tools`):** Dual lexical/semantic search (`Wording` and `Meaning` sliders) that explicitly explains missing prerequisites for unavailable tools.
- **Migration hygiene:** `0.1.3` projects retain their document formats; older `0.1` projects back up originals under `.n2/source-format-originals/`.

## Relevance to `developing-today/code` & ROC Arcade Catalog (`#28437`)

- **Host graphics backend choice (native vs SDL3):** HBMAME `0.289.8`'s trade-off mirrors [`bevy-020-2d-feature-collection-vs-sdl3-for-roc-arcade.md`](./bevy-020-2d-feature-collection-vs-sdl3-for-roc-arcade.md): skipping SDL removes Space-switch animations and simplifies signing/bundling on macOS, while keeping SDL3/wgpu can stay slightly faster on heavy shader pipelines. Keep host renderer abstraction thin (e.g., [`wgpu`/`naga`](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)) so ROC Arcade cartridges never couple to Metal, Vulkan, or SDL directly.
- **Input provider fallback:** Notice how native macOS controller frameworks still required a dedicated `macjoy` fallback for arbitrary USB arcade sticks. ROC Arcade host adapters should keep raw HID/evdev stick fallbacks alongside OS gamepad APIs.
- **Audio bus contract:** N2's non-restarting muted-bus semantics (e.g., keeping `Music` / `SFX` / `Weather` running in phase while muted) is a clean pattern for ROC Arcade cabinet attract mode vs. active coin-op audio ducking without desyncing rhythm/looping tracks.
- **Live-vs-Scene diffing:** Adopting a `Review scene change` preview (diffing runtime tweaks back to static cartridge/level definitions) directly improves iterative tuning for Bevy-hosted ROC Arcade tools and headless replay debugging.
- **Cross-platform / Wasm / Android:** Both HBMAME's macOS-only native shell and N2's Windows/Linux desktop alpha highlight that _editor/cabinet shells_ remain OS-specific; portable game logic stays best isolated inside Wasm/Roc cartridges.

## Newly Queued Follow-Ups

- **`RomM` and `RomP` self-hosted game library servers** — inspect architecture, metadata scraping, and browser streaming vs. ROC Arcade cartridge catalog (`#28437`).
- **`OpenEmu-Silicon`** (`github.com/nickybmon/OpenEmu-Silicon`) & **RetroArch true-Metal 3D core release** once upstream merges out of early builds in Q1 2027.
- **`ARMSX2`** macOS Hardcore RetroAchievements parity status.

## Primary Sources

- [MAME on Modern Macs — December 2026 (HBMAME `0.289.8`, RetroArch Metal 3D cores, ARMSX2, DJCJ Arcade)](https://mameonmacs.blogspot.com/2026/12/?m=0)
- [N2 Bevy Editor `0.1.4` Alpha Patch Notes — Dec 21, 2026 (SteamDB build `27559455`)](https://steamdb.info/patchnotes/27559455/)
- [Spesoft Arcade Emulator `0.289.1` Announcement — Dec 26, 2026 (vendor claims, unverified)](https://www.spesoft.com/news/it-may-just-be-the-dream-mame-version-2026-12-26-1e9ca107/)
