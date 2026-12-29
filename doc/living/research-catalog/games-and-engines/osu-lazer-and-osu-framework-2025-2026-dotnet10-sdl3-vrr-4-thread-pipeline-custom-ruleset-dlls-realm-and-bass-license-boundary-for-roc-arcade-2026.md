# osu!lazer & osu!framework (2025–2026): .NET 10, SDL3, VRR Frame Sync, 4-Thread Pipeline, Custom Ruleset DLLs, Realm DB, and BASS License Boundary for ROC Arcade

- **Status:** active (Researched `2026-12-26`; next refresh `2027-06-26`)
- **Lane / Category:** Lane 1 — Games & Engines (`games-and-engines`)
- **Refs:** `#20785`, `#28437` (`doc/roc-arcade-program/`)
- **Primary Upstream:** [`ppy/osu`](https://github.com/ppy/osu/releases) (`2026.1211.1-tachyon` / Dec 2026 rolling releases), [`ppy/osu-framework`](https://github.com/ppy/osu-framework/releases) (`2026.1222.0`, Dec 21, 2026)

## 1. Executive Summary & Architectural Signal

`osu!lazer` (`ppy/osu`) and its underlying 2D application runtime `osu!framework` (`ppy/osu-framework`) form one of the most battle-tested open-source rhythm-arcade stacks in production. Running on **.NET 10.0** ([.NET 10 upgrade](https://github.com/ppy/osu-framework/actions/runs/27198540586)) with **SDL3** (`ppy.SDL3-CS`, [PR #6755](https://github.com/ppy/osu-framework/actions/runs/26225904505)), **Veldrid** (`ppy.Veldrid` supporting OpenGL, Vulkan, Metal, and Direct3D 11), and an explicit **4-thread execution model** ([Threading Wiki](https://github.com/ppy/osu-framework/wiki/Threading)), `osu!lazer` demonstrates how a single host shell can run multiple distinct game modes ("rulesets") at sub-millisecond input polling rates across Windows, macOS, Linux, Android, and iOS.

For **ROC Arcade (`#28437`)**, `osu!lazer` offers three high-signal architectural lessons and two sharp cautionary boundaries:

1. **Dedicated Input/Audio/Update/Draw separation + VRR frame sync** (`#6813`, Oct 2026) achieves up to 3× lower VSync presentation latency on VRR displays ([`2026.1008.0`](https://github.com/ppy/osu-framework/releases)).
2. **Unsandboxed custom ruleset DLLs** (`%AppData%/osu/rulesets` / `~/.local/share/osu/rulesets`) prove the ergonomic value of a multi-game host shell—but also expose **fragile ABI coupling** (rolling client releases routinely break third-party rulesets until rebuilt) and **security/anti-cheat risk** (in-process C# assemblies have full host access, leading to ban warnings on tooling rulesets).
3. **Commercial audio middleware inside an MIT framework**: although `osu!framework` is MIT-licensed and `osu!lazer` code is MIT (with game assets under CC BY-NC 4.0), audio playback still depends on **Un4seen's proprietary BASS (`2.4.18.3`) / BASSmix** stack ([issue #6562](https://github.com/ppy/osu-framework/issues/6562)), blocking clean commercial/OSS-only redistribution without a BASS commercial license.

## 2. 2025–2026 Evolution & Verified Release Timeline

| Date            | Project / Tag                                                                                                                                                             | Verified Change                                                                                                                                       | Significance                                                                                                                                     |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| Apr 2025        | `osu-framework` [`#6562`](https://github.com/ppy/osu-framework/issues/6562)                                                                                               | Open-source BASS replacement discussion                                                                                                               | Highlights MIT vs. commercial BASS licensing friction for downstream games                                                                       |
| Oct 2025        | `osu-framework` [`#6647`](https://github.com/ppy/osu-framework/issues/6647)                                                                                               | BASS env-var latency tuning                                                                                                                           | Reported 1.5 ms to 6.5 ms audio latency drop in contributor tests                                                                                |
| Mid-2026        | `osu-framework` ([.NET 10](https://github.com/ppy/osu-framework/actions/runs/27198540586), [SDL3 `#6755`](https://github.com/ppy/osu-framework/actions/runs/26225904505)) | Upgraded to **.NET 10.0** & migrated default windowing/input to **SDL3**                                                                              | Modernized Wayland/Android/controller stack; exposed NVIDIA Wayland mid-game regressions ([issues](https://github.com/ppy/osu-framework/issues)) |
| Oct 8, 2026     | `osu-framework` [`2026.1008.0`](https://github.com/ppy/osu-framework/releases)                                                                                            | **VRR frame sync** (`#6813`), **BASS `2.4.18.3`** (`#6833`), STB over Android `BitmapFactory` (`#6817`)                                               | Up to 3× lower VSync latency on VRR displays; faster deterministic Android image decoding                                                        |
| Nov 10–24, 2026 | `osu-framework` [`2026.1111.0`](https://github.com/ppy/osu-framework/releases)–`2026.1124.0`                                                                              | WASAPI device-change audio reinit (`#6844`), `bassmix` update (`#6850`), **OpenTabletDriver `0.6.8.1`** (`#6854`)                                     | Hot-plug audio recovery and first-class low-latency tablet input without external drivers                                                        |
| Dec 3–21, 2026  | `osu-framework` [`2026.1203.0`](https://github.com/ppy/osu-framework/releases)–`2026.1222.0`                                                                              | **Android max refresh rate** (`#6759`), reverted regressive micro-optimisations                                                                       | Unlocks 90/120/144 Hz mobile rhythm play on Android devices                                                                                      |
| Dec 11–24, 2026 | `ppy/osu` [`2026.1211.1-tachyon`](https://newreleases.io/project/github/ppy/osu/release/2026.1211.1-tachyon) & [Dec releases](https://github.com/ppy/osu/releases)        | New results screen (`#39311`/`#39326`), replay progress scrubbing (`#39272`), matchmaking rating history API (`#39235`), Realm schema sync (`#39348`) | Active `tachyon` pre-release cadence alongside mainline lazer                                                                                    |

## 3. Core Architecture & Design Trade-Offs

### 3.1 Four-Thread Execution Model & Scheduler

Per the [`osu!framework` Threading Wiki](https://github.com/ppy/osu-framework/wiki/Threading) and [Environment Variables](https://github.com/ppy/osu-framework/wiki/Environment-variables), `OSU_EXECUTION_MODE` supports `MultiThreaded` (default) and `SingleThread` (interleaved on one OS thread for deterministic debugging/testing):

- **Input thread (~1000 Hz):** polls SDL3 window/input events and forwards them to drawables.
- **Audio thread (~1000 Hz):** drives the OS audio subsystem via BASS (`AudioComponent` calls enqueue thread-safely without manual `Schedule()`).
- **Update thread (~2× framerate limit):** runs `UpdateSubTree()` / `Update()` across the drawable scene graph; `Drawable.Scheduler` (`Schedule`, `AddOnce`, `AddDelayed`) marshals cross-thread mutations safely.
- **Draw thread (at framerate limit):** dispatches GPU draw calls through `VeldridRenderer` (`opengl`, `vulkan`, `metal`, `direct3d11`) or legacy `GLRenderer`, with `OSU_GRAPHICS_NO_SSBO=1` UBO fallback for constrained GPUs.
- **Async disposal queue:** removed drawables dispose asynchronously on the .NET thread pool to prevent main-thread hitching (suppressible via `Remove()` / `Clear(false)`).

**Trade-off:** Decoupling 1000 Hz input/audio from GPU presentation dramatically lowers perceived input-to-audio latency compared to lockstep 60 Hz loops, but complicates deterministic lockstep replay unless every gameplay event is timestamped against the audio/gameplay clock rather than raw frame index.

### 3.2 Custom Rulesets (Desktop-Only Unsandboxed DLLs)

`osu!lazer` generalizes its four built-in modes into a pluggable `Ruleset` interface, spawning community rulesets (e.g., [`Beamographic/rush`](https://github.com/Beamographic/rush), `bosu`, `tau`, `touhosu`, `osu!fps` tracked on [`rulesets.info`](https://rulesets.info/status)).

- **Failure Mode 1 — ABI Fragility:** Because rulesets are raw .NET `.dll` assemblies loaded directly against `osu.Game`, rolling lazer releases routinely break binary compatibility (for example, `2026.920.0` crashed `bosu`, `Sandbox`, `Swing`, and `touhosu` until rebuilt).
- **Failure Mode 2 — Zero Sandboxing & Platform Lockout:** Custom rulesets execute arbitrary desktop C# in-process (unavailable on mobile/Wasm). Tooling rulesets such as [`osu-EditorModdedTestPlay`](https://github.com/fuyukiSmkw/osu-EditorModdedTestPlay) carry explicit warnings against online play due to anti-cheat/account-ban risk.

### 3.3 Realm Embedded Database & Schema Forward-Incompatibility

`osu!lazer` stores beatmap metadata, collections, and local scores in an embedded **Realm** (`client.realm`) database rather than SQLite.

- **Failure Mode — Cross-Version Downgrade Trap:** As documented in [`ppy/osu#32581`](https://github.com/ppy/osu/issues/32581), launching an older client against a `client.realm` migrated by a newer build (e.g., `tachyon` vs. mainline or dual-boot Linux/Windows) backs up the DB to `client_newer_version.realm` and starts a fresh empty DB; if any score is imported into the empty DB before updating, automatic recovery aborts and requires manual file renaming.

### 3.4 Cross-Platform, Android, and WebAssembly Status

- **Desktop & Mobile:** Production-grade on Windows, macOS, Linux (AppImage/native), Android (max refresh rate `#6759`, STB decoding `#6817`), and iOS.
- **WebAssembly / Browser:** [`osu!framework`](https://sourceforge.net/projects/osu-framework.mirror/files/2026.1111.0/2026.1111.0%20source%20code.zip/) lists browser WASM support as **early-stage**; community tools such as [`osu-pp-extension`](https://github.com/winterbirdhere/osu-pp-extension) compile `ppy.osu.Game` difficulty/pp logic to .NET browser WASM, not the full BASS/SDL3/Veldrid interactive client.

## 4. License & Supply-Chain Boundary

| Component                          | License                                                                                                                                 | Implication for `developing-today/code`                                                             |
| ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| `ppy/osu-framework`                | MIT                                                                                                                                     | Safe architectural reference; .NET/C# stack is outside our Rust/Roc/Zig core                        |
| `ppy/osu` (code / assets)          | MIT (code) + **CC BY-NC 4.0** (assets) ([AUR `.SRCINFO`](https://aur.archlinux.org/cgit/aur.git/tree/.SRCINFO?h=osu-lazer-tachyon-bin)) | Never reuse upstream osu! artwork/sounds in commercial or MIT-clean repos                           |
| Un4seen BASS / BASSmix / BASS.ASIO | **Proprietary** (free non-commercial; paid commercial license) ([`#6562`](https://github.com/ppy/osu-framework/issues/6562))            | Confirms why ROC Arcade must stay on MIT/Apache/Unlicense audio (`miniaudio`, `Kira`, `SDL3_mixer`) |

## 5. Concrete Relevance to ROC Arcade (`#28437`) & `id`

1. **Adopt 4-Stage Pipeline Ideas Without Unsandboxed DLLs:** ROC Arcade's Rust/Zig host should borrow `osu!framework`'s **VRR frame-sync mode** (cutting VSync latency on VRR panels), **Android max-refresh-rate negotiation**, and **WASAPI/audio hot-plug reinitialization**, while keeping game cartridges strictly inside a **versioned, capability-gated Wasm/Roc ABI** (avoiding `osu!lazer`'s rolling-DLL breakage and desktop-only restriction).
2. **Keep Audio 100% Open-Source:** Pair `miniaudio` / `SDL3_mixer` / `Kira` with audio-clock timestamped input queues so ROC Arcade gets low-latency rhythm timing without BASS licensing entanglement.
3. **Avoid Forward-Incompatible Local Databases:** For ROC Arcade's cartridge/score catalog and `id` local stores, prefer forward-readable SQLite/append-only logs with explicit schema-version gates that refuse destructive empty-DB creation on downgrade (preventing the `client_newer_version.realm` failure mode).
4. **Built-In Diagnostic Overlays (`Ctrl+F1`/`F2`/`F11`):** `osu!framework`'s built-in draw visualiser, texture atlas viewer, and frame-timing overlay (plus touch-triggered stats on Android) are a strong model for ROC Arcade's host debug HUD.

## 6. Related Research Catalog Notes

- [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)
- [ITGmania 1.0–1.3 Rhythm Arcade Engine (SyncBias, WASAPI, HIDAPI Lights)](./itgmania-10-to-13-2025-2026-gplv3-stepmania-rhythm-arcade-engine-pack-ini-syncbias-wasapi-hidapi-lights-and-stepparity-for-roc-arcade-2026.md)
- [SDL3 3.4: SDL_GPU API, App Callbacks, and Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
- [OpenRA 2026 Playtests: .NET 10, ARM64, Fixed-Point Lockstep, and GPLv3 Boundary](./openra-2026-playtests-dotnet10-arm64-fixed-point-lockstep-miniyaml-traits-replays-and-gplv3-boundary-for-roc-arcade-2026.md)
- [miniaudio 0.11.22–0.11.26: Split C Header, AAudio, AudioWorklet, and Ring-Buffer Safety](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md)
- [WASM-4 & Firefly Zero: WebAssembly Fantasy Consoles, 64 KB ROMs, and Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
