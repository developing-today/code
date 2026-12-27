# ShadowBlip `InputPlumber` (`0.78`–`0.86`, 2025–2026): Rust Linux Input Routing (`evdev`/`hidraw` -> `uinput`/`uhid`), SteamOS 3.9 Adoption, and Cabinet/Handheld Input Contracts for `ROC Arcade`

- **Status:** active (Researched `2026-12-26`; next refresh `2027-06-26`)
- **Lane / Category:** Lane 1 — Games & Engines (`games-and-engines`)
- **Refs:** `#20785`, `#28437`
- **Primary Upstream:** [`ShadowBlip/InputPlumber` Releases (`v0.78.0` -> `v0.83.1` -> `v0.86.1`)](https://github.com/ShadowBlip/InputPlumber/releases), [SteamOS 3.9 `InputPlumber` Package Audit (`ally-x20-steamos`)](https://github.com/cchulo/ally-x20-steamos/blob/main/docs/inputplumber.md), [ChimeraOS Release Notes (`InputPlumber` & `OpenGamepadUI`)](https://github.com/ChimeraOS/chimeraos/wiki/Release-Notes), [openSUSE `inputplumber.spec` (`GPL-3.0-or-later`)](https://build.opensuse.org/projects/openSUSE:42:Factory-Candidates-Check/packages/inputplumber/files/inputplumber.spec?expand=0), [`ValveSoftware/SteamOS#2853`](https://github.com/ValveSoftware/SteamOS/issues/2853), [`ShadowBlip/InputPlumber#604`](https://github.com/ShadowBlip/InputPlumber/issues/604), [`DroidDeck` Sandbox Progress Log](https://github.com/Droid-Deck/DroidDeck/blob/main/docs/progress-log.md)

## 1. Executive Summary & Architectural Signal

On modern Linux handhelds and living-room arcade appliances (SteamOS, Bazzite, ChimeraOS), controller hardware has outgrown simple USB HID gamepads: devices combine standard `evdev` buttons, vendor-specific `hidraw` paddles/QAM/Armoury-Crate buttons, IIO gyroscopes/accelerometers, capacitive touchpads, and custom haptic motors. **ShadowBlip `InputPlumber`** is a pure-Rust Linux system daemon (`GPL-3.0-or-later`) that acts as an open-source, compositor-agnostic input router and virtual controller synthesizer—filling the role of an open-source system-level Steam Input layer.

In 2026, `InputPlumber` crossed from enthusiast Linux handheld distros into mainstream SteamOS infrastructure:

1. **SteamOS 3.8 & 3.9 Native Adoption:** Valve's official SteamOS package repositories (`jupiter-3.8`, `extra-3.9`, `extra-main`) ship unpatched upstream **`inputplumber 0.78.0`** (built July 21, 2026) as a `systemd` D-Bus service (`org.shadowblip.InputPlumber`), with **`0.83.1`** promoted to `extra-staging` in late October 2026 while upstream continued rapidly through **`v0.84.0` -> `v0.86.1`** in November–December 2026 ([SteamOS `InputPlumber` Audit](https://github.com/cchulo/ally-x20-steamos/blob/main/docs/inputplumber.md); [`InputPlumber` Releases](https://github.com/ShadowBlip/InputPlumber/releases)).
2. **Composite Device -> Virtual `uhid`/`uinput` Architecture:** `InputPlumber` merges heterogeneous physical inputs (`evdev`, `hidraw`, IIO IMU) into a single `CompositeDevice` driven by declarative YAML profiles (`/usr/share/inputplumber/devices/*.yaml`) and emits standardized virtual target devices via kernel `uinput` and **`uhid`**—notably a virtual **DualSense Edge (`DS5 Edge`)** controller that exposes gyro, rear paddles, and touchpad events to games and SDL3 without proprietary drivers ([ChimeraOS Release Notes](https://github.com/ChimeraOS/chimeraos/wiki/Release-Notes)).
3. **Clear OS-Boundary vs. Host-Boundary Separation for `ROC Arcade`:** Because `InputPlumber` requires root/`uinput`/`uhid`/`hidraw` access (making it unusable inside unprivileged app sandboxes like Flatpak, Android, or Wasm) and is licensed **`GPL-3.0-or-later`**, `ROC Arcade` should treat it strictly as an **external Linux appliance OS service** (paired with [Valve Gamescope](./valve-gamescope-316-to-3171-2025-2026-drm-kms-direct-scanout-async-vulkan-compute-vrr-hdr-luts-and-cabinet-appliance-failure-modes-for-roc-arcade-2026.md) and [Batocera](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md)), while keeping the `ROC Arcade` host itself on standard **`SDL3` Gamepad / W3C Gamepad / Android `InputDevice`** APIs.

## 2. 2025–2026 Evolution & Verified Release Timeline

| Date            | Release / Event                                                                                                                                                                         | Verified Milestone                                                                                                                                      | Significance                                                                      |
| --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| Jul 2025        | [ChimeraOS (`InputPlumber 0.40.0`)](https://github.com/ChimeraOS/chimeraos/wiki/Release-Notes)                                                                                          | DualSense Edge virtual target (`DS5 Edge`) for universal handheld gyro; Lizard Mode desktop KB/mouse fallback; PowerStation + OpenGamepadUI integration | Established open-source alternative to Steam Input on Linux handhelds             |
| Jun 10, 2026    | [`InputPlumber#604`](https://github.com/ShadowBlip/InputPlumber/issues/604)                                                                                                             | Legion Go S SIPO touchpad erratic behavior tracked against `0.78.0` on Bazzite `44.x`                                                                   | Highlighted firmware/HID descriptor fragility when intercepting vendor touchpads  |
| Jul 21, 2026    | [`v0.78.0`](https://newreleases.io/project/github/ShadowBlip/InputPlumber/release/v0.78.0)                                                                                              | Shipped unpatched in Valve SteamOS `jupiter-3.8` and `extra-3.9` (`inputplumber-0.78.0-1.pkg.tar.zst`) with `50-rog_ally*.yaml` profiles                | Mainstream SteamOS adoption as system-level input daemon                          |
| Aug 21, 2026    | [`v0.78.1`](https://newreleases.io/project/github/ShadowBlip/InputPlumber/release/v0.78.1)                                                                                              | Fixed macro `'up'` event clearing bug                                                                                                                   | Critical for fighting/arcade macros and button-release determinism                |
| Sep 28, 2026    | [`ValveSoftware/SteamOS#2853`](https://github.com/ValveSoftware/SteamOS/issues/2853)                                                                                                    | ROG Ally Z1E Armoury Crate button issues traced to SteamOS lagging on `0.78.0` vs. upstream `0.79.1+`                                                   | Demonstrated distro-pin lag risk on rapidly evolving hardware profiles            |
| Oct 21–27, 2026 | [`v0.83.0`](https://newreleases.io/project/github/ShadowBlip/InputPlumber/release/v0.83.0) / [`v0.83.1`](https://newreleases.io/project/github/ShadowBlip/InputPlumber/release/v0.83.1) | Event filtering fixes, AYANEO haptics gain scaling, expanded handheld YAML profiles; promoted to SteamOS `extra-staging` (Oct 27, 2026)                 | Major stabilization wave; openSUSE Factory packaging confirmed `GPL-3.0-or-later` |
| Nov – Dec 2026  | [`v0.84.0` -> `v0.86.1`](https://github.com/ShadowBlip/InputPlumber/releases)                                                                                                           | Continued rapid monthly minor releases                                                                                                                  | Active upstream velocity; appliance images must track profiles closely            |

## 3. Architecture & Comparison with Other Gamepad Stacks

### 3.1 How `InputPlumber` Routes Linux Input

```text
Physical Devices (/dev/input/event*, /dev/hidraw*, /sys/bus/iio)
        │  (exclusive EVIOCGRAB / hidraw read)
        ▼
InputPlumber Daemon (Rust, systemd Type=dbus, org.shadowblip.InputPlumber)
  ├── YAML Device Profiles (/usr/share/inputplumber/devices/*.yaml)
  ├── CompositeDevice Router (chord macros, deadzones, gyro->mouse, Lizard Mode)
  └── D-Bus Control Plane (per-game profile switching via launcher/OpenGamepadUI)
        │  (virtual kernel device creation via /dev/uinput & /dev/uhid)
        ▼
Virtual Target Devices (Xbox 360, DualSense Edge / DS5, Steam Deck, KB/Mouse)
        │
        ▼
ROC Arcade Host (SDL3 Gamepad / evdev) -> Cartridge Fixed-Tick Input Frame
```

### 3.2 Comparing Linux & Cross-Platform Input Layers

| Dimension                    | `InputPlumber` (`0.78`–`0.86`)                                           | `SDL3` Gamepad / `hidapi`                                        | `gilrs` (Rust)                                          | JVS / JAMMA Hardware IO                                 |
| ---------------------------- | ------------------------------------------------------------------------ | ---------------------------------------------------------------- | ------------------------------------------------------- | ------------------------------------------------------- |
| **Layer**                    | Privileged Linux OS daemon (`systemd` + D-Bus)                           | Cross-platform user-space library (Linux/Win/macOS/Android/Wasm) | Cross-platform Rust user-space library                  | Dedicated arcade cabinet serial/GPIO IO                 |
| **Virtual Device Synthesis** | Yes (`uinput` + `uhid` virtual DS5 Edge / Xbox / KB+Mouse)               | No (reads physical/virtual devices directly)                     | No                                                      | N/A (hardware polling)                                  |
| **Extra Latency Risk**       | Low-to-moderate (extra kernel -> userspace -> kernel hop + chord timers) | Minimal (direct `evdev`/`hidraw` read in game loop)              | Minimal (direct `evdev` read)                           | Deterministic 1-frame (~16.67 ms) or sub-ms USB polling |
| **License**                  | **`GPL-3.0-or-later`** (safe across D-Bus / `uinput` OS boundary)        | `zlib` (permissive)                                              | `Apache-2.0 OR MIT`                                     | Open/vendor specs                                       |
| **Sandbox / Android / Wasm** | **No** (requires root, `uinput`, `uhid`)                                 | **Yes** (desktop, Android JNI, Emscripten/Wasm)                  | Partial (desktop/Linux/Win/macOS; limited Wasm/Android) | Cabinet-only                                            |

## 4. Failure Modes, Latency Hazards & Licensing Guardrails

1. **Extra Userspace Hop & Chord-Timer Latency:** Every remapped event traverses `kernel -> InputPlumber -> uinput/uhid -> kernel -> game host`. While normal button passthrough is sub-millisecond on modern Linux kernels, **timed chord macros** (e.g., holding `Guide+A` to open a Quick Access Menu, or software-debounced combo keys) can delay button-down delivery by tens of milliseconds—violating [ROC Arcade's input-to-photon latency budget](./arcade-input-to-photon-latency-budget-for-roc-arcade.md) if bound to gameplay face buttons. Keep chords strictly on non-gameplay meta buttons (`Guide`/`Menu`/`Coin`/`Service`).
2. **Double-Input & Missing `EVIOCGRAB` Races:** If a game host reads `/dev/hidraw*` directly (as `SDL3` does for Sony/Nintendo controllers when `SDL_HINT_JOYSTICK_HIDAPI` is enabled) while `InputPlumber` also emits a virtual `uhid` controller without hiding the physical `hidraw` node, the host sees **two controllers for one physical pad**—breaking 1P/2P arcade cabinet slot assignment.
3. **Macro Stickiness & Release Bugs:** Bugs like the `v0.78.1` macro `'up'` clearing defect illustrate why cartridge-critical inputs (fighting-game SOCD cleaning, 1-frame parry/shoryuken inputs, rhythm-game timing) must never rely on OS-level macro layers; SOCD cleaning (Left+Right = Neutral, Up+Down = Neutral or Up-priority per tournament rule) belongs **inside the deterministic `ROC Arcade` host input normalizer** before entering the cartridge state or rollback netplay buffer.
4. **Hardware Profile Drift vs. Distro Pinning:** As seen in `ValveSoftware/SteamOS#2853` (`0.78.0` vs. `0.79.1+` / `0.83.1`) and `#604` (Legion Go S touchpad), handheld vendor HID protocols change with every BIOS/hardware revision. Appliance OS builds must decouple YAML device profile updates from core runtime releases.
5. **Strict `GPL-3.0-or-later` & Sandbox Isolation:** Never embed `InputPlumber` Rust source into `developing-today/code` MIT/Apache binaries, and never assume `InputPlumber` is present on Android, macOS, Windows, Wasm, or Flatpak sandboxes ([`DroidDeck` Log](https://github.com/Droid-Deck/DroidDeck/blob/main/docs/progress-log.md)).

## 5. Concrete Relevance to `ROC Arcade` (`#28437`)

1. **Linux Cabinet & Handheld Appliance Layer (Optional OS Component):** When deploying `ROC Arcade` on Linux handhelds (Steam Deck, ROG Ally, Legion Go) or custom living-room/cabinet NixOS/Batocera images alongside [Gamescope](./valve-gamescope-316-to-3171-2025-2026-drm-kms-direct-scanout-async-vulkan-compute-vrr-hdr-luts-and-cabinet-appliance-failure-modes-for-roc-arcade-2026.md), `InputPlumber` provides clean, declarative YAML mapping for weird handheld QAM/back buttons, gyro, and "Lizard Mode" maintenance fallback—controllable over D-Bus (`org.shadowblip.InputPlumber`) from the `ROC Arcade` launcher shell without linking GPL code.
2. **Deterministic Host Input Normalizer (`SDL3` + In-Host SOCD):** The `ROC Arcade` host itself should consume standard `SDL3` Gamepad events ([SDL3 3.4](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)), deduplicate physical `hidraw` vs. virtual `uhid` instances by device path/VID:PID, and apply deterministic **SOCD cleaning** and fixed-tick bitmask quantization _inside_ the host before feeding cartridges or GGRS rollback netplay.
3. **Arcade Cabinet Test Matrix:** Pair `InputPlumber`'s virtual `uinput`/`uhid` injection capability with headless CI or appliance soak testing to synthesize deterministic 1P–4P arcade stick, fightstick SOCD, and hot-plug disconnect/reconnect sequences against the `ROC Arcade` shell.

## 6. Related Catalog Entries & Newly Queued Follow-Ups

- **Related Existing Articles:**
  - [Valve `Gamescope` `3.16`–`3.17.1`: DRM/KMS Direct Scanout & Cabinet Failure Modes](./valve-gamescope-316-to-3171-2025-2026-drm-kms-direct-scanout-async-vulkan-compute-vrr-hdr-luts-and-cabinet-appliance-failure-modes-for-roc-arcade-2026.md)
  - [Batocera Linux `v43`–`v44`: Wayland `labwc`, Lightguns & Cabinet Appliance Architecture](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md)
  - [Arcade Input-to-Photon Latency Budget for `ROC Arcade`](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)
  - [Zero Internal Lag Input Pipeline & Preemptive Frames for `ROC Arcade`](./zero-internal-lag-input-pipeline-and-preemptive-frames-for-roc-arcade.md)
  - [`exA-Arcadia` & JVS/JAMMA Arcade Hardware Standards (1-Frame IO & 60 Hz Contracts)](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)
  - [`SDL3` `3.4`: `SDL_GPU` API, App Callbacks & Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
  - [Linux Handheld CFW 2026 (`muOS`, `KNULLI`, `ROCKNIX`, `PortMaster`)](./linux-handheld-cfw-2026-muos-andromeda-knulli-scarab-rocknix-and-portmaster-packaging.md)
- **Newly Queued Research Candidates (Lane 1):**
  1. **`Dear ImGui 1.92` (`ImTextureData` Dynamic Font Atlas, `SDL3`/`SDL_GPU` Backend & `ImPlot 1.0`) vs. `egui 0.38`** for `ROC Arcade` cartridge debuggers, frame-steppers, and memory inspectors.
  2. **`SameBoy 1.0+` (MIT Cycle-Accurate Game Boy / GBC Preservation Core, Open Boot ROMs & APU/PPU Accuracy Tests)** vs. `MesenCE` / `mGBA` for `ROC Arcade` hardware-quirk test harnesses.
  3. **`GP2040-CE` (Open-Source RP2040/RP2350 Arcade Fightstick Firmware, 1000 Hz Polling, SOCD Modes & Web Configurator)** for physical `ROC Arcade` cabinet/fightstick reference hardware.
  4. **`Jolt Physics 5.x` (Standalone C++ & Rust `jolt-physics` Bindings, Cross-Platform Determinism & State Snapshots)** vs. `Rapier 0.30` and `Box3D` for 3D `ROC Arcade` titles.
