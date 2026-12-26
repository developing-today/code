# `exA-Arcadia` 4-Slot Cartridge & `JVS` Cabinet Lessons for `ROC Arcade`

- **Status**: `r2` (Deep Architecture & Host Contract Translation)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-06-25`
- **Parent Epic**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [`exA-Arcadia` (`v1.6.1`) & `JVS`/`JAMMA` Arcade Hardware Standards (2025–2026)](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)
  - [Targeting `<= 1–2` Frame Input-to-Photon Latency in `#28437` ROC Arcade Software Hosts](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)
  - [`GP2040-CE` (`RP2040`) Low-Latency Arcade Controller Stack](../games-engines/gp2040-ce-rp2040-low-latency-arcade-controller-stack.md)
  - [`MAME` `0.285`–`0.289` & `FBNeo` / Fightcade (2026)](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
  - [ROC Arcade Requirements Ledger](../../../roc-arcade-program/REQUIREMENTS.md)

## 1. Executive Summary & Architectural Goal

Commercial arcade systems solve a harder operational problem than consumer PC games: **zero-configuration offline uptime, deterministic `60 Hz` cabinet display contracts, multi-game slot switching, and auditable sub-frame-to-1-frame I/O responsiveness**. Studying **`exA-Arcadia` (`System v1.6.1`)** and the **`JVS` / `JVS'` (JAMMA Video Standard)** bus yields concrete, directly transferable software contracts for the **`ROC Arcade`** host specification (`#28437`, `doc/roc-arcade-program/REQUIREMENTS.md` R1–R15)—without inheriting `exA-Arcadia`'s ~$2,800 commercial hardware cost or rigid `60 Hz`-only ceiling.

This document resolves the three open `r1` host-design questions: (1) cartridge manifest declarations for aspect ratio and `tate`/`yoko`/`180°` rotation, (2) separated `I/O poll latency` vs. `simulation+render latency` HUD telemetry, and (3) Linux cabinet input transport (`GP2040-CE` USB HID default vs. optional `ModernJVS` RS-485 bridge).

## 2. Commercial Hardware Lineage & Contract Breakdown

Arcade cabinet I/O and cartridge contracts evolved across three eras ([`exA-Arcadia` Deep Dive](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md), [exA-Arcadia Overview](https://grokipedia.com/page/exa_arcadia)):

1. **Classic `JAMMA` (1985)**: 56-pin edge connector carrying direct dry-contact switches and analog 15 kHz RGB video—zero OS/bus latency, but single-board wiring and fixed resolution.
2. **`JVS` (1997) & `JVS'` (JVS Dash)**: Decoupled game boards from control panels over a daisy-chained RS-485 serial bus (physically using USB Type-A/B connectors carrying RS-485 electrical signals—not USB HID). Standard `JVS` supports up to `5 m` daisy-chained runs; `JVS'` extends to `30 m` and lowers bus polling latency ([Vewlix Control Panel & `JVS'` Overview](https://www.accio.com/plp/vewlix-control-panel)). On Linux/DIY cabinets, **`ModernJVS`** (an `OpenJVS` fork updated for Linux `libgpiod` + USB RS-485 converters) emulates JVS I/O boards ([`dazzaXx/ModernJVS` GitHub](https://github.com/dazzaXx/ModernJVS), [Emulation General Wiki — Arcade Emulators](https://emulation.gametechwiki.com/index.php/Arcade_emulators)).
3. **`exA-Arcadia` (`v1.6.1`, 2019–2026)**: Modeled on SNK's offline Neo Geo MVS multi-slot concept to reject always-online revenue-share DRM (NESiCAxLive / ALL.Net). Locks up to **4 physical ROM cartridges** into one board, enforces a strict **`60 Hz`** display contract (`480p`/`720p`/`768p`/`1080p`/`4K`, no `1440p`), exposes hardware orientation via **physical DIP switches** (`DIP 1` = `tate`/`yoko`, `DIP 2` = `480p`/HD, `DIP 3` = `180°` flip), and documents **`Input Lag: 1 Frame`** with the explicit engineering qualification that this measures the **I/O test layer, not per-game render latency**.

## 3. Translating `exA-Arcadia` & `JVS` Contracts into `ROC Arcade` (`#28437`)

### 3.1 Cartridge Manifest Schema (`app.toml`): Aspect Ratio & `tate`/`yoko`/`180°` Orientation

`exA-Arcadia` proves that orientation and aspect ratio must be **host-declared hardware contracts** read before boot, not ad-hoc per-game settings menus. Every `ROC Arcade` cartridge (`pkgs/id/apps/<slug>/app.toml`) should declare a `[display]` table mirroring `DIP 1`–`DIP 3` in software:

```toml
[display]
native_width = 1080
native_height = 1920
preferred_aspect = "3:4"                 # "4:3" | "3:4" | "16:9" | "9:16" | "1:1"
supported_orientations = ["tate_cw", "tate_ccw", "yoko_pillarbox"]
default_orientation = "tate_cw"          # mirrors exA DIP 1 (vertical vs. horizontal)
allow_flip_180 = true                    # mirrors exA DIP 3 (cocktail / inverted mount)
frame_pacing = "60hz_fixed"              # "60hz_fixed" | "vrr_capped"
```

- **Host Behavior**: The `ROC Arcade` host (desktop, Linux cabinet, Android, or `pkgs/id-explorer/super/` 3D arcade room) reads `[display]` before initializing the swapchain, applying rotation matrices and bezel/integer scaling uniformly so vertical shmups (`tate`) work identically on a rotated 16:9 cabinet monitor, a portrait Android phone, or a pillarboxed desktop window.
- **Invariant Check**: `catalog.py --check` (Requirement R15) can validate that every `[display]` block specifies valid aspect/orientation enums and matches generated cabinet icon/screenshot orientation.

### 3.2 Separated Latency Telemetry HUD: I/O Poll vs. Simulation + Render

Borrowing `exA-Arcadia`'s disciplined separation between its `1 Frame` I/O test and per-game performance, the `ROC Arcade` debug HUD should **never** collapse latency into a single opaque FPS counter. Instead, expose two independent latency pipelines per frame:

| Telemetry Channel                           | What It Measures                                                                                         | Target Budget (`60 Hz` = `16.67 ms`)                                                 | Diagnostic Purpose                                                                     |
| :------------------------------------------ | :------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------- |
| **`io_poll_ms` / `io_poll_frames`**         | Hardware/OS input event timestamp (`evdev`/`hidapi`/`ModernJVS`/WebGamepad) → host input snapshot commit | `<= 1.0 ms` (`<= 0.06` frames) on `GP2040-CE` 1000 Hz USB HID; `<= 1` frame on `JVS` | Isolates bad USB cables, Bluetooth polling jitter, or RS-485 bus stalls from game code |
| **`sim_step_ms`**                           | Pure Roc fixed-timestep simulation (`update`) duration                                                   | `<= 4.0 ms` (`<= 0.24` frames)                                                       | Catches Roc allocation spikes or quadratic collision loops                             |
| **`render_present_ms` + `swapchain_depth`** | Frame encode + GPU submit + display present (`MaxFramesInFlight <= 2`, target `1` on Wayland `fifo_v1`)  | `<= 16.67 ms` (`<= 1.0` frame total render queue)                                    | Surfaces compositor triple-buffering bloat or vsync stalls                             |
| **`total_input_to_photon_est_ms`**          | Sum of `io_poll_ms` + `sim_step_ms` + `render_present_ms` (excluding panel scanout)                      | `<= 25–33 ms` (`<= 1.5–2.0` frames)                                                  | End-to-end budget tracking for `#28437`                                                |

### 3.3 Linux Cabinet Input Architecture: `GP2040-CE` Default + Optional `ModernJVS`

| Transport                                      | Hardware Path                                                | Latency & Polling                                                         | Recommendation for `ROC Arcade`                                                                                                                                 |
| :--------------------------------------------- | :----------------------------------------------------------- | :------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`GP2040-CE` (RP2040 USB HID)**               | Standard USB-C/A → Linux `evdev` / `hidapi` / WebHID         | Up to 1000 Hz (`1 ms` polling), sub-frame hardware debounce               | **Primary default** for desktop, DIY cabinets, and home builds (zero RS-485 dongle, works on Linux/macOS/Windows/Android/Web)                                   |
| **`ModernJVS` (`libgpiod` + USB RS-485)**      | Commercial JVS I/O board ↔ USB RS-485 adapter ↔ Linux daemon | Standard JVS (`<= 1` frame I/O test); `JVS'` extends cable runs to `30 m` | **Optional Linux cabinet feature flag** (`--features jvs-modernjvs`) strictly for dropping `ROC Arcade` into existing commercial Vewlix/Astro City JVS cabinets |
| **Raw `JAMMA` Adapter (J-PAC / JAMMA-to-USB)** | 56-pin JAMMA edge → USB HID encoder                          | 1000 Hz USB HID (encoder-dependent)                                       | Supported automatically via standard USB HID / `evdev` mapping                                                                                                  |

Keeping `ModernJVS` behind an optional Linux-only adapter trait (`InputBackend`) avoids forcing RS-485 dependencies onto desktop/web/Android builds while preserving first-class compatibility with commercial JVS cabinets.

### 3.4 Offline 4-Slot Attract Mode & Immutable Cabinet Registry

`exA-Arcadia`'s 4-slot offline cartridge switching maps directly onto `ROC Arcade`'s **Arcade Room + Warehouse** architecture (`doc/roc-arcade-program/REQUIREMENTS.md` R11–R14):

- **Zero Cloud Kill-Switch**: All cartridges, assets, replay overlays (`id-replay-overlay`), and high-score ledgers (`id-roguelike` / `id` local graph) must boot and rotate completely offline.
- **4-Slot Attract-Mode Rotation**: A physical cabinet or kiosk deployment can pin 4 featured `app.toml` slugs into a local `cabinet-slots.toml` (plus `Auto Quit` single-game lock for dedicated tournament cabinets), cycling attract demos on idle timeout without mutating `pkgs/id-explorer/super/cabinet-registry.json` indices (R12).

## 4. Trade-Offs & Failure Modes

1. **Cable & Audio-Routing Pitfalls**: Just as `exA-Arcadia` silently fails JVS handshakes on charge-only USB cables and mutes HDMI audio when 3.5 mm line-out is plugged in, Linux `ROC Arcade` cabinets must emit explicit boot-time preflight diagnostics (detecting active audio sink, `evdev`/JVS device presence, and actual refresh rate via DRM/Wayland).
2. **`60 Hz` Lock vs. `120 Hz` / VRR**: Locking simulation ticks to a deterministic `60 Hz` fixed timestep guarantees arcade replay determinism (`id-replay-overlay` R9), while allowing `120 Hz` / VRR hosts to reduce present-queue latency via decoupled presentation (avoiding `exA-Arcadia`'s hard `60 Hz`-only hardware ceiling).
3. **RS-485 Bus Complexity**: `ModernJVS` requires a dedicated USB RS-485 transceiver and proper termination; misconfigured serial timeouts stall the entire I/O loop if polled synchronously on the render thread. Always isolate JVS polling onto a dedicated input thread publishing lock-free snapshots.

## 5. Cross-Platform, Wasm & Android Implications

- **Android**: Portrait smartphones are natural `tate` cabinets—declaring `supported_orientations = ["tate_cw", "yoko_pillarbox"]` in `app.toml` lets `id` Android lock portrait orientation automatically for vertical shmups while honoring 60/120 Hz `Choreographer` frame pacing.
- **Browser / WebAssembly (`pkgs/id-explorer/super/`)**: Browsers cannot access raw RS-485/JVS or arbitrary `evdev` timestamps, and `requestAnimationFrame` + Gamepad API polling introduces browser-compositor latency. The HUD should clearly flag `transport = "web_gamepad"` and report estimated frame-queue depth rather than fabricating sub-millisecond hardware I/O numbers.
- **Linux KMS / Wayland Cabinets**: Direct DRM/KMS (`LinuxKMS` or Wayland `fifo_v1`) with `MaxFramesInFlight = 1` gives `ROC Arcade` its closest software approximation to dedicated commercial arcade boards.

## 6. Evidence Discipline (Verified Facts vs. Vendor Claims vs. Speculation)

- **Verified Facts**:
  - `exA-Arcadia` (`System v1.6.1`) supports 4 physical cartridges, offline operation, strict `JVS`/`JVS'` I/O (no direct USB HID), `480p`/`720p`/`768p`/`1080p`/`4K` at `60 Hz`, DIP 1–3 (`tate`/`yoko`, `480p`/HD, `180°`), and explicitly qualifies its `1 Frame` input lag spec as an I/O test rather than per-game performance ([`exA-Arcadia` Companion Deep Dive](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)).
  - `ModernJVS` is an open-source fork of `OpenJVS` for emulating JVS I/O boards over a USB RS-485 converter on Linux ([`dazzaXx/ModernJVS`](https://github.com/dazzaXx/ModernJVS), [Emulation General Wiki](https://emulation.gametechwiki.com/index.php/Arcade_emulators)).
- **Vendor / Secondary Claims**:
  - Sub-0.25-frame `JVS'` esports latency claims ([Vewlix Control Panel Overview](https://www.accio.com/plp/vewlix-control-panel)) and commercial kit/cartridge pricing (`~$2,800` / `$1,300`–`$2,000` in [Grokipedia](https://grokipedia.com/page/exa_arcadia)) come from vendor/secondary summaries rather than independent high-speed camera benchmarks.
- **Speculation / Open Questions**:
  - Whether `ROC Arcade` Linux cabinets will need hardware coin-acceptor / ticket-dispenser JVS commands, or strictly player switch/analog-axis polling.

## 7. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **Roc & `ROC Arcade` (`#28437`)**: Standardize the `[display]` manifest block in `app.toml`, separate `io_poll_ms` vs. `sim_step_ms` + `render_present_ms` in the host HUD, and keep the pure-Roc simulation strictly `60 Hz` deterministic so replays (`id-replay-overlay`) stay bit-identical across desktop, Android, web, and cabinet hosts.
- **Super (`pkgs/id-explorer/super/`)**: Mirror `exA-Arcadia`'s 4-slot attract mode via a kiosk/featured-slot rotation mode that respects the immutable `cabinet-registry.json` contract (R12) and uses `[display]` orientation metadata to render vertical (`tate`) vs. horizontal (`yoko`) 3D cabinet screens accurately.
- **Launchpad & `id`**: Store offline high-score/attempt ledgers (`id-roguelike`, R8) and cabinet slot presets locally in the `id` graph so cabinets boot with zero network dependency and optionally sync scores when a node reconnects to **Fleet**.

## 8. Primary Citations

- [`dazzaXx/ModernJVS` — JVS Arcade I/O Board Emulator (GitHub)](https://github.com/dazzaXx/ModernJVS)
- [Emulation General Wiki — Arcade Emulators (`OpenJVS` / `ModernJVS` & `exA-Arcadia`)](https://emulation.gametechwiki.com/index.php/Arcade_emulators)
- [Grokipedia — `exA-Arcadia` Architecture & Hardware Overview (Jan 2026)](https://grokipedia.com/page/exa_arcadia)
- [Accio — Vewlix Control Panel & `JVS'` (`JVS Dash`) Overview (Nov 2026)](https://www.accio.com/plp/vewlix-control-panel)
- [`exA-Arcadia` (`v1.6.1`) & `JVS`/`JAMMA` Companion Deep Dive](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)
