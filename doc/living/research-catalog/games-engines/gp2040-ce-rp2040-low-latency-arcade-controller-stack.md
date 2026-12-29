---
slug: gp2040-ce-rp2040-low-latency-arcade-controller-stack
title: "GP2040-CE (RP2040) Open-Source Arcade Stick Firmware & Sub-Millisecond USB Polling"
category: games-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - mister-fpga-superstation-one-snac-vs-software-runahead-2026.md
  - ggrs-matchbox-rust-webrtc-rollback-netcode-wasm-2026.md
  - ../crosscutting/latency-ladder.md
---

# `GP2040-CE` (`RP2040`) Open-Source Arcade Stick Firmware & Sub-Millisecond USB Polling

## Executive Summary

**`GP2040-CE`** (Community Edition, `OpenStickCommunity/GP2040-CE`) is the de facto open-source arcade-controller firmware for Raspberry Pi **`RP2040`** microcontrollers, supporting **90+ boards**, **18 USB input modes**, a built-in **Web Configurator**, and **`1000 Hz` (`1 ms`) USB Full-Speed polling** with **`0.76 ms` average input latency in XInput** and **`0.91 ms` in PS5 mode** (measured on `v0.7.12` via the `inputlag.science` methodology, with **`v0.8.0`** shipping December 24, 2026 adding native PS5 support and shared USB report scheduling). Crucially for `#28437` ROC Arcade latency testing, a `1000 Hz` `GP2040-CE` stick reaches sub-millisecond fidelity on **native Linux `evdev`**, whereas **Chromium/Wasm browser builds** hit a hard **`4 ms` (`~250 Hz`) internal polling floor** (`device/gamepad/gamepad_provider.cc`) further quantized by `requestAnimationFrame` display refresh—meaning display refresh rate (`60 Hz` -> `144 Hz`) dominates browser input lag far more than controller polling above `250 Hz`.

## Architecture, History & Evolution

1. **`RP2040` Silicon & USB Full-Speed Ceiling**:
   - The Raspberry Pi `RP2040` integrates dual ARM Cortex-M0+ cores and a native USB 1.1 Full-Speed controller (`12 Mbps`), whose `1 ms` frame interval sets a hard **`1000 Hz`** silicon polling ceiling for single-MCU `RP2040` boards (breaking past `1000 Hz` to `8 kHz` requires USB High-Speed PHYs or dual-MCU designs).
2. **`GP2040-CE` `v0.7.12` -> `v0.8.0` (Dec 24, 2026)**:
   - `GP2040-CE` abstracts physical GPIO pins into canonical logical buttons (`B1`–`B4`, `L1`/`L2`, `R1`/`R2`, `S1`/`S2`, cardinal directions), allowing one firmware codebase to project across **18 input modes** (XInput, Generic HID, Keyboard, Nintendo Switch / Switch 2 Pro, PS3/PS4/PS5, Xbox One, Original Xbox, and mini consoles) selectable at boot via held buttons or GPIO pins.
   - A built-in **Web Configurator** (hosted over USB virtual networking in 9 languages, zero host software required) configures pin mapping, profiles, debounce, SOCD rules, OLED status bars, and USB host-port passthrough authentication.
   - **`v0.8.0`** (December 24, 2026) marked the project's largest release: native PS5 support, shared USB report scheduling latency improvements, and removal of the legacy SOCD Selection Slider add-on in favor of direct pin-mapped SOCD actions.

## Mechanics, Protocols & State Models

### Native (`evdev`) vs. Browser Gamepad API Latency Pipeline

Understanding where milliseconds accumulate prevents misattributing browser overhead to controller firmware:

| Pipeline Stage                                    | Native Linux (`evdev` / Raw Input)         | Chromium Browser (`navigator.getGamepads()`)      | Notes                                                                              |
| ------------------------------------------------- | ------------------------------------------ | ------------------------------------------------- | ---------------------------------------------------------------------------------- |
| Firmware Scan + USB Full-Speed Report (`1000 Hz`) | `0.76 ms` avg (XInput) / `0.91 ms` (PS5)   | `0.76 ms` avg (XInput)                            | `GP2040-CE v0.7.12` (`inputlag.science` method)                                    |
| OS Kernel Input Delivery                          | `< 0.5 ms` (`evdev` interrupt -> poll)     | `< 0.5 ms` (OS -> browser process)                | Unthrottled on native desktop                                                      |
| Browser Process Gamepad Poll                      | `0 ms` (bypassed)                          | `0`–`4 ms` (`2 ms` avg)                           | Chromium `kPollingIntervalMilliseconds = 4` (`~250 Hz` cap)                        |
| Page Read / Frame Gate (`rAF`)                    | Game tick decoupled or vsync-aligned       | `0`–`16.7 ms` (`60 Hz`) / `0`–`6.9 ms` (`144 Hz`) | `requestAnimationFrame` quantizes reads to monitor refresh                         |
| Display Scanout + Frame Queue (~1.5 frames avg)   | `~25 ms` (`60 Hz`) / `~10.4 ms` (`144 Hz`) | `~25 ms` (`60 Hz`) / `~10.4 ms` (`144 Hz`)        | Upgrading `60 Hz -> 144 Hz` saves `~14.6 ms` vs. `~3.5 ms` for `125 Hz -> 1000 Hz` |

- **Measurement Trap**: Browser-based polling tests reading `navigator.getGamepads()` inside `requestAnimationFrame` measure the monitor's refresh rate (`~60 Hz` on a `60 Hz` display), not the USB bus. Even with a tight `MessageChannel` loop reading `Gamepad.timestamp`, Chromium's `4 ms` provider timer caps observable reports at `~250 Hz`—so a `1000 Hz` `GP2040-CE` stick can only be certified natively (`evdev` / hardware optical-electrical tester), never via a browser webpage.

### Tournament SOCD Cleaning Standards (Hardware vs. Game Code)

**SOCD (Simultaneous Opposite Cardinal Directions)** occurs on all-button ("leverless" / Hit Box-style) controllers and keyboards when a player holds `Left + Right` or `Up + Down` simultaneously—states physically impossible on a mechanical arcade lever.

- **GP2040-CE Built-In Modes**:
  - `Neutral` (**default**): `Left + Right -> Neutral`, `Up + Down -> Neutral`. Never emits an impossible stick state; complies with modern fighting-game tournament standards (e.g., Capcom Pro Tour neutral-SOCD rules).
  - `Up Priority`: `Up + Down -> Up`, `Left + Right -> Neutral` (legacy Hit Box behavior).
  - `Last Win` (`2IP` / Last Input Priority): The most recently pressed opposite direction wins; releasing it restores the held direction (popular in platformers and rapid micro-walk setups, restricted in some tournaments).
  - `First Win`: The initially held direction stays active until released.
  - `Off`: Passes raw simultaneous bits through (useful for rhythm games requiring simultaneous Left + Right). **Protocol Constraint**: PS3, PS4, Nintendo Switch, Switch Pro, Switch 2 Pro, and NEOGEO mini modes forbid `Off` and automatically coerce `Off` to `Neutral`.
- **Advanced SOCD & Precedence**: `GP2040-CE` provides 4 custom slots (`SOCD-1`–`SOCD-4`) pairing independent `Up+Down` and `Left+Right` policies. Precedence is strictly deterministic: **held SOCD pin/switch > active profile override > global Settings**.
- **Hardware vs. Game Code Division**: Hardware SOCD guarantees consistent behavior across legacy/emulated games that crash or exhibit glitches on impossible cardinal inputs (e.g., simultaneous Left+Right charge-partitioning exploits). However, **ROC Arcade games must still implement deterministic software SOCD cleaning** (`Neutral` default, configurable per genre) because keyboard players and `Off`-mode controllers bypass hardware SOCD, and rollback netcode (`GGRS`) requires identical input canonicalization across native, keyboard, and WebAssembly peers.

## Design Trade-Offs & Failure Modes

- **Default `5 ms` Debounce vs. Switch Chatter (Issue `#1588`)**: `GP2040-CE` ships with a `5 ms` debounce delay by default. While `5 ms` prevents chatter on most microswitches, users on hot-swap low-profile leverless boards (e.g., Haute42) have reported double inputs triggered by unseated hot-swap sockets, bent pins, or noisy switch release bounce that behave differently when debounce is set to `0 ms` vs. `5 ms`. For ROC Arcade hardware latency benchmarks, always record the exact debounce setting (`0 ms` vs. `5 ms`) alongside firmware version and input mode.
- **Forced Setup Mode & Tournament Locks**: `Forced Setup Mode` prevents accidental input-mode or Web Configurator triggers during play, though `GP2040-CE` intentionally keeps the 4-second `S2 + B3 + B4` Web Config recovery combo un-disableable so boards cannot be soft-bricked.
- **USB Full-Speed Hub Contention**: Plugging a `1000 Hz` `GP2040-CE` stick behind a crowded USB 2.0 hub sharing webcams or audio interfaces can introduce jitter and dropped frames; connect directly to a root port during `#28437` latency instrumentation.
- **Console Authentication Passthrough**: Native PS5/Xbox One modes require either an authenticated USB passthrough dongle on the board's USB host port or specific protocol handshakes, adding minor setup complexity compared to plug-and-play XInput / Generic HID on Linux and Windows.

## Cross-Platform, Wasm & Android Implications

- **Linux / SteamOS / Windows Native**: XInput and Generic HID modes deliver full `1000 Hz` (`< 1 ms`) polling with zero driver installation.
- **WebAssembly (Browser)**: Constrained by Chromium's `4 ms` (`250 Hz`) gamepad provider timer and `requestAnimationFrame` cadence. ROC Arcade web builds should surface a transparent diagnostic banner noting browser polling limits rather than claiming `1000 Hz` in-browser polling, and prioritize low-latency rendering (avoiding extra compositor frame queues and recommending `120 Hz`–`240 Hz` displays).
- **Android (USB-C OTG)**: `RP2040` boards draw minimal bus power and enumerate cleanly over USB-C OTG in Generic HID / XInput / Switch modes, making `GP2040-CE` a portable hardware test fixture for Android `id` / `Roc` builds without Bluetooth polling jitter (`125 Hz`–`250 Hz` variable).

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Roc` (`#28437` ROC Arcade Program)**: Adopt a standardized `RP2040` `GP2040-CE` (`v0.8.0+`, XInput mode, `1000 Hz`, documented debounce `0 ms` / `5 ms`, `Neutral` SOCD) as the open-source hardware reference controller for `#28437` input-to-photon benchmarks across native Linux `evdev`, Android USB-OTG, and Wasm browser targets. Pair hardware SOCD with mandatory deterministic software SOCD in ROC's input layer so keyboard and stick players stay fair in rollback netcode (`GGRS`).
- **`id`**: Reuse ROC's deterministic input-canonicalization and `evdev`/Gamepad-API abstraction for interactive `id` canvases and local multiplayer mini-apps.
- **`Launchpad`**: Include a headless/native `evdev` latency-harness profile in `Launchpad` dev environments so contributors can benchmark input-to-photon regressions on real `GP2040-CE` hardware before shipping releases.
- **`Super` & `Fleet`**: Automated hardware-in-the-loop (HIL) test rigs in homelab `Fleet` runners can drive a `GP2040-CE` `RP2040` (or GPIO-triggered synthetic button pulses) to measure end-to-end display/audio latency automatically in CI without manual human button presses.

## Epistemic Hygiene: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `GP2040-CE` supports 18 input modes, 90+ `RP2040` boards, a 9-language built-in Web Configurator, and `v0.8.0` shipped December 24, 2026 (`OpenStickCommunity/GP2040-CE` README & Releases).
  - Official `GP2040-CE` docs define 5 built-in SOCD modes (`Neutral` default, `Up Priority`, `Last Win`, `First Win`, `Off`) plus 4 `Advanced SOCD` custom slots (`SOCD-1`–`SOCD-4`), and document that PS3/PS4/Switch/Switch 2/NEOGEO mini modes coerce `Off` to `Neutral`.
  - Chromium's `device/gamepad/gamepad_provider.cc` polls connected gamepads on a `4 ms` timer (`kPollingIntervalMilliseconds = 4`, `~250 Hz` ceiling), and `requestAnimationFrame` gates webpage reads to display refresh (`dev.to/jackwind`, Dec 20, 2026).
  - `GP2040-CE` uses a `5 ms` default debounce delay (`OpenStickCommunity/GP2040-CE#1588`).
- **Vendor / Project Claims**:
  - `OpenStickCommunity` reports `0.76 ms` average input latency in XInput and `0.91 ms` in PS5 mode on `v0.7.12` at `1000 Hz` using the `inputlag.science` methodology, and states `v0.8.0` adds shared USB report scheduling latency improvements (`GP2040-CE` README & Releases).
- **Speculation / Design Recommendations**:
  - Exact `v0.8.0` vs. `v0.7.12` sub-millisecond deltas on our specific `#28437` ROC Arcade test rig remain unmeasured until benchmarked locally with an optical-electrical latency tester.
  - Using GPIO-driven `RP2040` hardware-in-the-loop fixtures in `Fleet` CI runners is a proposed architecture for automated regression testing, not an existing implemented runner.

## Related Catalog Entries

- [`MiSTer FPGA` (`SuperStation One`, 2026) vs. Software Emulation (`Run-Ahead`): Input Latency, `SNAC` & 24-Bit Analog CRT DAC](mister-fpga-superstation-one-snac-vs-software-runahead-2026.md)
- [`GGRS` & `Matchbox` Rust WebRTC Rollback Netcode for Wasm (2026)](ggrs-matchbox-rust-webrtc-rollback-netcode-wasm-2026.md)
- [Cross-Cutting Latency Ladder](../crosscutting/latency-ladder.md)

## Primary Citations

- [GitHub — `OpenStickCommunity/GP2040-CE` (Architecture, Input Modes, `v0.7.12` `inputlag.science` Latency)](https://github.com/OpenStickCommunity/GP2040-CE)
- [GitHub — `OpenStickCommunity/GP2040-CE` Releases (`v0.8.0`, Dec 24, 2026)](https://github.com/OpenStickCommunity/GP2040-CE/releases)
- [GP2040-CE Official Docs — SOCD Cleaning & Advanced SOCD](https://gp2040-ce.info/socd-cleaning/)
- [GP2040-CE Official Docs — Web Configurator Settings (`Debounce`, `Forced Setup Mode`, `Input Modes`)](https://gp2040-ce.info/web-configurator/settings/)
- [GitHub — `OpenStickCommunity/GP2040-CE#1588` (Debounce Delay & Mechanical Switch Chatter Discussion)](https://github.com/OpenStickCommunity/GP2040-CE/issues/1588)
- [DEV Community — Browser Gamepad API Polling Ceiling (`kPollingIntervalMilliseconds = 4`, Dec 20, 2026)](https://dev.to/jackwind/your-browser-gamepad-polling-test-is-probably-measuring-your-monitor-1ij3)
- [r/MiSTerFPGA — `SNAC` & `GP2040-CE` Latency Discussion](https://www.reddit.com/r/MiSTerFPGA/comments/1ioctsh/thinking_of_getting_a_mister_have_some_questions/)
