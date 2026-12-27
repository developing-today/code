# Valve `Gamescope` (`3.16`–`3.17.1`, 2025–2026): DRM/KMS Direct Scanout, Async Vulkan Compute, VRR/HDR 3D LUTs & Cabinet Appliance Failure Modes for `roc-arcade`

- **Status**: Living Research Entry (Producer-complete, statically audited)
- **Category**: Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Last Verified**: 2026-12-26
- **Related Issues**: `Refs #20785`, `Refs #28437`
- **Companion Entries**:
  - [Batocera Linux v43–v44 Wayland (`labwc`), Lightguns & Cabinet Appliance Architecture](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md)
  - [Arcade Input-to-Photon Latency Budget for `roc-arcade`](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)
  - [RetroArch 1.22.2 vCRT Slang Shaders & HDR CRT Emulation](./retroarch-1222-vcrt-slang-shaders-and-hdr-crt-emulation-2026.md)
  - [SDL3 3.4 `SDL_GPU` API, App Callbacks & Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
  - [exA-Arcadia & JVS/JAMMA Arcade Hardware Standards (1-Frame I/O & 60 Hz Contracts)](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)
  - [Zero-Internal-Lag Input Pipeline & Preemptive Frames for `roc-arcade`](./zero-internal-lag-input-pipeline-and-preemptive-frames-for-roc-arcade.md)
  - [ES-DE 3.3–3.5.0 Multi-System Frontend & Dual-Screen Companion](./es-de-33-to-350-multi-system-frontend-gamelist-xml-dual-screen-companion-and-android-licensing-for-roc-arcade-2026.md)

## Executive Summary

With GNOME 50 removing X.Org session support and KDE Plasma 6.8 (October 2026) officially dropping X11 sessions, Wayland (`1.26.0`, July 2026; `wayland-protocols 1.50`, October 2026) is now the sole mainstream Linux display stack ([Wayland Wikipedia](<https://en.wikipedia.org/wiki/Wayland_(protocol)>)). For dedicated Linux arcade cabinets, living-room consoles, and handheld appliances running `roc-arcade`, **Valve's `Gamescope`** (`3.16.25` → `3.17.1`, late 2026) offers a purpose-built Wayland microcompositor engineered around three primitives that standard desktop compositors rarely combine cleanly ([GitHub `ValveSoftware/gamescope`](https://github.com/ValveSoftware/gamescope); [MAKO Gamescope Compatibility Matrix, Dec 12, 2026](https://github.com/eugeniosegala/MAKO/blob/main/engine/gamescope-compatibility.json)):

1. **Virtual Display Spoofing + Hardware Direct Scanout**: Gamescope presents an exact virtual resolution/refresh (`-w`/`-h`, `-r`) to the guest cartridge/emulator while routing frames to the physical panel via DRM/KMS direct scanout (backed by a **`libliftoff` fork with layer plane masks** as of December 2026), falling back to **async Vulkan compute compositing** so frames still reach the display promptly even when the game is saturating the GPU with the next frame.
2. **Built-In Integer Scaling, Upscalers & 3D LUT `looks`**: Native `-S integer`, `-S stretch`, FSR 1.0 (`-F fsr`), NIS v1.0.3 (`-F nis`), Snapdragon SGSR 1 with RCAS (`-F sgsr`), and custom **3D LUT `looks`** give pixel-art and retro arcade cartridges crisp scaling and color/accessibility transforms without injecting ReShade hooks.
3. **Hard Production Failure Modes (Especially on NVIDIA & Automation)**: Active late-2026 upstream issues document persistent **NVIDIA embedded/DRM 4K scan-out corruption** (`#2309`), **swallowed child exit codes** (`gamescope` always exits `0`, `#2540`), PipeWire disconnect crashes (`#2641`), and `libei` keyboard modifier drops on XWayland >= 24.1.5 (`#2571`)—requiring explicit hardware-matrix and launcher guardrails before adopting Gamescope as a `roc-arcade` cabinet shell ([GitHub `ValveSoftware/gamescope` Issues](https://github.com/ValveSoftware/gamescope/issues)).

## Architecture: Embedded DRM/KMS Session vs. Nested Microcompositor

Gamescope operates in two modes—**embedded session mode** (`gamescope-session`, owning DRM/KMS directly from a TTY/display manager like SteamOS Game Mode) and **nested mode** (running inside an existing Wayland/X11 desktop)—with DRM direct scanout benefits applying across its presentation pipeline ([CyberPulseTech Gamescope vs. Gamescope-Session, Nov 25, 2026](https://cyberpulstech.com/gamescope-vs-gamescope-session-wayland-frame-pacing-2026/)):

| Subsystem                    | Implementation in `Gamescope` (`3.16`–`3.17.1`)                                                                  | Arcade / `roc-arcade` Significance                                                                                              |
| :--------------------------- | :--------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------ |
| **Display Plane Allocation** | DRM/KMS atomic modesetting + `libliftoff` fork with layer plane masks (Dec 2026)                                 | Bypasses GPU compositing copy when single-plane scanout matches, preserving 1-frame latency budgets                             |
| **Compositing Fallback**     | Async Vulkan compute queue                                                                                       | Prevents next-frame GPU saturation from stalling presentation of the completed frame                                            |
| **Virtual Screen Spoofing**  | `-w`/`-h` (game), `-W`/`-H` (output), `-r` (active FPS cap), `-o` (unfocused FPS cap)                            | Lets fixed-resolution arcade cartridges (`320×240`, `480×270`, rotated TATE modes) run unchanged on ultrawide/4K/rotated panels |
| **Scaling & Color Pipeline** | `-S integer`/`stretch`, `-F fsr`/`nis`/`sgsr`, 3D LUT `looks`, Wayland BT.2100 HDR descriptions (Nov 2026)       | Clean integer pixel-art scaling and color-blindness / CRT-grade LUTs without per-cartridge shader hacks                         |
| **Driver Support Floor**     | AMD Mesa `20.3+`, Intel Mesa `21.2+`, NVIDIA proprietary `515.43.04+` (`nvidia-drm.modeset=1` default in `595+`) | AMD/Intel Mesa remain the Tier-1 appliance targets; NVIDIA DRM/KMS still exhibits 4K/HDR edge cases                             |

## Verified 2026 Failure Modes & Operational Pitfalls

Auditing [ValveSoftware/gamescope Issues](https://github.com/ValveSoftware/gamescope/issues) and [Issue #2309](https://github.com/ValveSoftware/gamescope/issues/2309) reveals concrete failure modes that directly impact arcade cabinet reliability and CI automation:

1. **NVIDIA Embedded/DRM 4K Scan-Out Corruption (`#2309`, Aug 2026)**: On NVIDIA RTX 4080 SUPER (driver `610.57.04` open kernel module, Linux `7.1.6`, HDMI 2.1 FRL), Gamescope `3.16.25` exhibits persistent scan-out corruption across **every 4K mode** (`3840×2160@30/60/120`, tracking resolution rather than pixel clock/bandwidth), while `1920×1080@120` and `2560×1440@120` render cleanly and `wlroots` (Hyprland) renders `4K@120` cleanly on identical hardware. Related late-2026 NVIDIA issues include HDMI hotplug black screens (`#2597`) and the Gamescope WSI layer advertising `A2R10G10B10 + HDR10` formats it then rejects in `vkCreateSwapchainKHR` (`#2584`).
2. **Child Exit-Code Swallowing (`#2540`, Nov 6, 2026)**: `gamescope` currently **always exits `0`** instead of propagating the exit status of the launched child command. Any `roc-arcade` cabinet watchdog, crash-recovery loop, or headless CI runner wrapping a cartridge in `gamescope` will silently misclassify crashes as clean exits unless it monitors the child PID or writes an explicit sentinel/exit-code file.
3. **PipeWire Stream Disconnect Crash (`#2641`, Dec 2026)**: Disconnecting a PipeWire capture consumer triggers a `destroy_buffer` assertion crash (`pipewire.cpp:54`)—a hazard for cabinets streaming gameplay via OBS/Moonlight/WebRTC alongside Gamescope.
4. **Input & Focus Edge Cases (`#2571`, `#2572`, `#2635`)**: In DRM/`libei` mode, `EIS_EVENT_KEYBOARD_KEY` via `wlserver_key()` omits `wl_keyboard.modifiers` (breaking Steam Input modifier combos on XWayland >= `24.1.5`), and nested Wayland mode can leave held mouse buttons stuck when the pointer leaves the Gamescope window.
5. **DPMS Idle GPU Burn (`#2647`, Dec 2026)**: Even with `drm_sleep_external_screen 1` and `GAMESCOPE_FPS_LIMIT=5`, background UI helpers (e.g., `steamwebhelper`) can keep burning ~10% GPU while `dpms=Off`, requiring explicit idle-suspend hooks for always-on arcade cabinets.

## Concrete Relevance & Recommendations for `roc-arcade` (`#28437`)

1. **Adopt AMD/Intel Mesa + `gamescope-session` as the Reference Linux Cabinet Display Wrapper (Keep `labwc` Fallback for NVIDIA)**: On AMD RDNA/APU or Intel mini-PCs and handhelds, running `roc-arcade` inside an embedded `gamescope` session with `-S integer` and `-w`/`-h` virtual resolution spoofing guarantees tear-free DRM/KMS direct scanout and effortless TATE (rotated vertical arcade) support without duplicating display-mode management inside the `roc-arcade` Rust/SDL3 host. On NVIDIA 4K/HDR setups, default to a standard Wayland compositor (`labwc` / KWin) until `#2309` and `#2584` are resolved.
2. **Never Trust `gamescope`'s Exit Code in Cabinet Watchdogs or CI**: Wrap the inner `roc-arcade` process in a tiny shim that records the true child exit status (or use a systemd/IPC watchdog) to work around `#2540`.
3. **Use Gamescope `looks` (3D LUTs) for Cabinet-Wide Color & Accessibility Profiles**: Rather than forcing every cartridge to implement color-blindness filters or panel calibration, expose cabinet-level 3D LUT selection at the display-wrapper layer while reserving Slang/WGSL CRT shaders for authentic scanline/phosphor emulation.
4. **Keep Display-Wrapper Concerns Strictly Outside the Cartridge ABI**: Cartridges targeting `roc-arcade` should render to a deterministic virtual framebuffer and frame-pacing contract (`60 Hz` / VRR-safe timestep) and remain completely agnostic to whether the host runs under `Gamescope`, `labwc`, Android `SurfaceView`, or WebGPU in a browser.

## Verification Checklist for Future `roc-arcade` Cabinet Integration PRs

- [ ] Test embedded `gamescope` (`>= 3.17.1`) with `-S integer` and rotated TATE virtual resolutions (`240×320`, `270×480`) on an AMD Mesa host and verify zero extra frame latency vs. bare DRM/KMS.
- [ ] Wrap child launch invocations with explicit exit-code propagation so `#2540` cannot mask cartridge crashes in CI or kiosk mode.
- [ ] Verify gamepad + keyboard modifier passthrough (`libei` / `evdev`) and PipeWire capture disconnect resilience (`#2641`) before enabling live streaming on cabinet builds.
