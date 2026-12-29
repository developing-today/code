# Sunshine (`v2025`–`v2026.1202`), Apollo/Artemis, Wolf (`v2026.11`–`v2026.12`) & Moonlight: Self-Hosted Low-Latency Game Streaming, Virtual Displays, Cert-Auth CVEs & MIT/GPLv3 Boundaries for `roc-arcade`

- **Status**: Living Research Entry (Producer-complete, statically audited)
- **Category**: Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Last Verified**: 2026-12-27
- **Related Issues**: `Refs #20785`, `Refs #28437`
- **Companion Entries**:
  - [Valve `Gamescope` (`3.16`–`3.17.1`): DRM/KMS Direct Scanout, Async Vulkan Compute, VRR/HDR 3D LUTs & Cabinet Appliance Failure Modes](./valve-gamescope-316-to-3171-2025-2026-drm-kms-direct-scanout-async-vulkan-compute-vrr-hdr-luts-and-cabinet-appliance-failure-modes-for-roc-arcade-2026.md)
  - [Batocera Linux v43–v44 Wayland (`labwc`), Lightguns & Cabinet Appliance Architecture](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md)
  - [InputPlumber `0.78`–`0.83` Rust Linux Gamepad Remapping Daemon & Cabinet Input Routing](./inputplumber-078-to-083-rust-linux-gamepad-remapping-daemon-evdev-hidraw-uhid-steamos-39-and-cabinet-input-routing-for-roc-arcade-2026.md)
  - [Arcade Input-to-Photon Latency Budget for `roc-arcade`](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)
  - [RomM 5.5.1 Refresh: Five Browser Runtimes, WebStation Streaming & Hash Sync](./romm-551-late-2026-refresh-five-browser-runtimes-webstation-streaming-hasheous-hash-sync-and-gamelist-export-2026.md)
  - [SDL3 3.4 `SDL_GPU` API, App Callbacks & Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
  - [GGRS & Matchbox Deterministic Rollback Netcode over WebRTC for Rust and Wasm](./ggrs-and-matchbox-deterministic-rollback-netcode-over-webrtc-for-rust-and-wasm-2026.md)

## Executive Summary

When running `roc-arcade` cartridges, native SDL3/`wgpu` cabinets, or GPU-accelerated homelab workloads remotely—streaming from a Linux or Windows host to an Android handheld, phone, living-room box, or thin client—the open-source **GameStream-compatible ecosystem** splits cleanly into three distinct server architectures paired with the **Moonlight** client protocol:

1. **LizardByte `Sunshine` (`v2025` → `v2026.1202.204451`, GPL-3.0)** is the canonical single-host desktop/game streaming server across Linux, Windows, macOS, and FreeBSD ([Sunshine Changelog `v2026.1202.204451`](https://docs.lizardbyte.dev/projects/sunshine/v2026.1202.204451/md_docs_2changelog.html); [Sunshine `v2026.914.233613` Release Notes](https://app.lizardbyte.dev/2026-09-14-v2026.914.233613/)). In 2026 it added Linux Vulkan encoding, FFmpeg 9 integration (including ARM64 NVENC DLL loading on NVIDIA RTX Spark and NVENC without CUDA), multi-plane Wayland DMA-BUF capture for `wlroots`, and XDG Portal token recovery—while also exposing **three instructive 2026 security failures** (`CVE-2026-32253` OpenSSL verify-callback bypass, `CVE-2026-111044` non-canonical PEM revocation bypass, and `GHSA-fp6g-27w5-489j` Linux capability privilege escalation via untrusted GUI modules).
2. **`Games on Whales — Wolf` (`v2026.11`–`v2026.12`, MIT)** re-architects Moonlight hosting as a **multi-tenant, headless, containerized streaming server** built on GStreamer, a Rust/Smithay micro Wayland compositor plugin (**`gst-wayland-display`**, MIT), virtual input (**`inputtino`**, later upstreamed into Sunshine via PR `#2606`), Fedora-based GPU containers, and a Go Kubernetes orchestrator (**`fenrir`**, MIT) ([GitHub `games-on-whales/wolf` Releases](https://github.com/games-on-whales/wolf/releases); [GitHub `games-on-whales`](https://github.com/games-on-whales)). Crucially, Wolf's **MIT license** avoids the GPL-3.0 copyleft boundary shared by Sunshine, Apollo, and `moonlight-common-c`.
3. **`Apollo` (`v0.3.x`–`v0.4.7-alpha.1`, GPL-3.0) & `Artemis`** (Moonlight Noir) extend Sunshine with a built-in per-client Plug-and-Play virtual display (**SudoVDA**, Windows-only today), per-client file/save swapping, and **least-privilege client permissions** (granting full access to the first paired device while restricting subsequent clients to View/List until approved) ([GitHub `ClassicOldSong/Apollo`](https://github.com/ClassicOldSong/Apollo); [Apollo Releases](https://github.com/ClassicOldSong/Apollo/releases)).

For `developing-today/code`, the sharpest architectural takeaways are: **(a)** treat `moonlight-common-c` and Sunshine as **out-of-process GPL-3.0 boundaries** while eyeing `gst-wayland-display` (MIT, Rust/Smithay) and `Wolf`/`Fenrir` (MIT) for Fleet/homelab headless arcade streaming; **(b)** mirror Sunshine's 2026 CVE post-mortems directly in `id-caps` and `Launchpad` (exact canonical certificate/key fingerprint matching on revocation, strict TLS verify callbacks, and zero ambient Linux capabilities in UI processes); and **(c)** recognize that `moonlight-common-c` depends on raw UDP (RTP + custom ENet), meaning pure-browser `roc-arcade` streaming still requires WebRTC/WebTransport bridging or local Wasm execution.

## Ecosystem Architecture & License Matrix

| Component                                    | Maintainer & Latest Verified Release                                     | License     | Host / Client Model                                     | Capture / Virtual Display                                                               | Key 2025–2026 Shift                                                                             |
| :------------------------------------------- | :----------------------------------------------------------------------- | :---------- | :------------------------------------------------------ | :-------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------- |
| **Sunshine**                                 | LizardByte (`v2026.1202.204451`, Dec 2026; `v2026.914.233613`, Sep 2026) | **GPL-3.0** | Single-host OS service (Linux, Windows, macOS, FreeBSD) | KMS, XDG Portal, `wlroots` multi-plane DMA-BUF, KWin, DXGI; external virtual displays   | FFmpeg 9, Linux Vulkan encode, NVENC w/o CUDA, 3 high/critical 2026 CVEs/GHSAs patched          |
| **Apollo / Artemis**                         | ClassicOldSong (`v0.4.7-alpha.1`, Aug 2025; active Sunshine fork)        | **GPL-3.0** | Single-host + enhanced Android client (`Artemis`)       | Built-in **SudoVDA** per-client PnP virtual display w/ HDR (Windows; Linux planned)     | Per-client fixed monitor ID, per-client save/config swap, granular client RBAC                  |
| **Wolf (+ `gst-wayland-display`, `fenrir`)** | Games on Whales (`v2026.12`, Dec 1, 2026; monthly CalVer)                | **MIT**     | Multi-tenant headless Docker/OCI + K8s (`fenrir`)       | **Rust/Smithay `gst-wayland-display`** micro-compositor GStreamer plugin + Sway default | Switched base image to Fedora (fresh Mesa); Sway replaced Gamescope for NVIDIA stability        |
| **`moonlight-common-c` / Clients**           | Moonlight (`moonlight-android` Android 16; `moonlight-qt` Qt6)           | **GPL-3.0** | Native client library (C) + Android, Qt, iOS, Embedded  | N/A (client decode: H.264, HEVC, AV1, HDR10, 7.1 Opus)                                  | E2E stream encryption, Android 16.1 keyboard capture, 16 gamepads, custom incompatible ENet ABI |

_License boundary note_: Verified directly from repository metadata—[`moonlight-stream/moonlight-common-c`](https://github.com/moonlight-stream/moonlight-common-c) is **GPL-3.0**, and [`games-on-whales/wolf`](https://github.com/games-on-whales), `gst-wayland-display`, `gow`, and `fenrir` are **MIT**. Redistributing an APK or binary linked against `moonlight-common-c` obligates full GPL-3.0 corresponding-source disclosure (as documented in downstream compliance checklists such as [`moonlight-vplus-r/NOTICE.md`](https://github.com/peterHPY/moonlight-vplus-r/blob/rebuilt/NOTICE.md)).

## Protocol Anatomy: Why GameStream/Moonlight Is Fast—and Hard to Run in Pure Wasm

The Moonlight protocol (reverse-engineered from NVIDIA GameStream and extended by Sunshine/Wolf) separates control, media, and input onto distinct transports inside [`moonlight-common-c`](https://github.com/moonlight-stream/moonlight-common-c) (54 public `Li*` API functions):

1. **Pairing & Control Plane (HTTPS + TLS client certs)**: Clients pair using a PIN exchange over HTTPS and receive a client X.509 certificate used to authenticate subsequent app-listing, launch, and teardown RPCs.
2. **Session Negotiation (RTSP)**: Negotiates video resolution, FPS, codec (`H.264`, `HEVC`, `AV1`), HDR metadata, surround audio channels (`Opus` up to 7.1), and end-to-end stream encryption keys (Mbed TLS / OpenSSL).
3. **Media Plane (UDP RTP + `nanors` Reed-Solomon FEC)**: Encoded video and audio frames travel over raw UDP with `nanors` Reed-Solomon Forward Error Correction so minor packet loss recovers without TCP head-of-line blocking or IDR keyframe stalls.
4. **Input & Control Feedback (Custom Modified ENet over UDP)**: Gamepad, mouse, keyboard, stylus, and motion/gyro events travel over a **heavily modified ENet library** with breaking API/ABI changes. Upstream explicitly warns that dynamically linking a system `libenet` crashes the client ([`moonlight-common-c` README](https://github.com/moonlight-stream/moonlight-common-c)).

**Wasm & Browser Implications**: Because the media and input planes rely on raw UDP sockets (RTP + ENet), compiling `moonlight-common-c` with Emscripten does **not** yield a drop-in browser client. Even advanced Emscripten/`wasm2js` ports like [`Moonlight-CivSwitch`](https://github.com/XITRIX/Moonlight-CivSwitch/blob/master/tools/wasm2js/README.md) (Nov 2026) note that Emscripten's stock POSIX sockets depend on `MEMFS`/WebSockets rather than native UDP, requiring custom linker wrappers targeting native platform UDP sockets and cooperative Asyncify fibers (with strict 16-byte C stack alignment and specialized `GF` byte-lookup FEC kernels to avoid IDR recovery stalls at 40–80 Mbps). Consequently, pure-browser streaming for `roc-arcade` or `Launchpad` must either:

- Run the cartridge locally in Wasm (zero network round-trip; preferred for 2D/fantasy-console `roc-arcade` titles), or
- Bridge video/input through **WebRTC** or **WebTransport** (similar to `GGRS`/`Matchbox` data channels or RomM's WebStation) rather than expecting a browser to speak native Moonlight UDP.

## Deep Dive: 2025–2026 Evolution Across Sunshine, Apollo & Wolf

### 1. LizardByte Sunshine (`v2025` → `v2026.1202.204451`)

Sunshine's 2025–2026 release cadence (`v2025.118` → `v2026.516.143833` → `v2026.906.222525` → `v2026.914.233613` → `v2026.1202.204451`) modernized both its Linux capture stack and its encoder pipeline ([LizardByte Blog Archive](https://app.lizardbyte.dev/blog/page5/); [SourceForge Mirror `v2026.516.143833`](https://sourceforge.net/projects/sunshine.mirror/files/v2026.516.143833/); [`v2026.914.233613` Release Notes](https://app.lizardbyte.dev/2026-09-14-v2026.914.233613/)):

- **FFmpeg 9 & Hardware Encoding**: Upgraded to **FFmpeg 9**, adding Linux **Vulkan video encoding** (`vkGetDeviceQueue2` with FFmpeg 9.0 queue flags, `#5675`), NVENC support in Linux builds without CUDA (`#5698`), ARM64 NVENC DLL loading on NVIDIA RTX Spark (`#5682`), and fixes preventing AV1 encoder probes from clobbering HEVC capability detection (`#5554`).
- **Wayland Capture Hardening**: Fixed multi-plane DMA-BUF export for `wlroots` capture (`#5699`), corrected KWin variable-rate capture behavior (`#5705`), enabled high-priority EGL contexts for XDG Desktop Portal + VA-API (`#5709`), and added one-click stale XDG Portal restore-token clearing in the Web UI (`#5701`).
- **Network & Input Controls**: Enforced `bind_address` consistently across IPv4/dual-stack interfaces and Web UI links (`#5700`); added Windows `gamepad_driver` selection (requiring Virtual HID Driver `>= 2026.914.1218.10` or falling back cleanly to `ViGEmBus`, `#5653`); and fixed idle power wakeups (stopping 500 ms polling loops when not streaming, `#4051`).

### 2. Apollo/Artemis & Linux Headless Virtual Displays

A chronic pain point of stock Sunshine is **display mismatch**: streaming a 16:9 desktop monitor to a 19.5:9 Android phone or 16:10 handheld forces letterboxing, manual resolution hacks, or physical HDMI dummy plugs.

- **Apollo (`ClassicOldSong/Apollo`)** solves this on Windows via **SudoVDA**, dynamically spawning a PnP HDR virtual monitor matching each client's exact resolution and refresh rate on connect and tearing it down on disconnect—while assigning a **fixed virtual monitor identity per client** so Windows natively remembers layout/scaling ([`ClassicOldSong/Apollo`](https://github.com/ClassicOldSong/Apollo)). Apollo `v0.3.6`–`v0.4.7-alpha.1` also added headless dGPU rendering without dummy plugs, per-client file/config/save swapping, and `Terminate on Pause` ([Apollo Releases](https://github.com/ClassicOldSong/Apollo/releases)).
- **Linux Wayland Userspace Pattern (No Kernel Modules)**: On KDE Plasma 6 / Wayland, projects such as [`sunshine-kde-virtual-display`](https://github.com/jhonsnake/sunshine-kde-virtual-display) demonstrate a clean, uninstallable userspace alternative using stock Sunshine's `global_prep_cmd` (`do`/`undo`) hooks: on connect, read `SUNSHINE_CLIENT_WIDTH`/`HEIGHT`, spawn `krfb-virtualmonitor` (`capture=kwin`), acquire a sleep inhibitor, and disable the physical display; on disconnect, **re-enable the physical monitor first** (preventing a blind host if teardown fails), then destroy the virtual output. This avoids `evdi-dkms` kernel module rebuilds across kernel upgrades.

### 3. Games on Whales — Wolf (`v2026.11`–`v2026.12`, MIT)

Where Sunshine and Apollo stream a single user desktop, **Wolf** treats each Moonlight session as an isolated, headless containerized workload ([`games-on-whales/wolf` Releases](https://github.com/games-on-whales/wolf/releases); [`games-on-whales` Org](https://github.com/games-on-whales)):

- **Rust Micro-Compositor Inside GStreamer**: `gst-wayland-display` (Rust, built on **Smithay**, MIT) embeds a headless Wayland compositor directly as a GStreamer source element—feeding frames straight into NVENC, VA-API (with multi-GPU `vapostproc` device binding fixed in `#560`), or software encoders without a physical display or X11 server.
- **Compositor Pragmatism (`Sway` over `Gamescope`)**: Wolf switched its default inner compositor from `Gamescope` to **Sway** due to driver reliability issues on recent NVIDIA drivers (aligning directly with the late-2026 NVIDIA DRM/KMS scan-out issues documented in our `Gamescope` catalog entry), and bumped `gst-wayland-display` to resolve NVIDIA Blackwell black screens.
- **Modular Reusability & K8s Fleet Orchestration**: Wolf spun out **`inputtino`** (virtual mouse/keyboard/DualSense/Joypad with gyro, touchpad, LED, rumble—merged into upstream Sunshine), switched its container base from Ubuntu to **Fedora** in `v2026.11` for fresher Mesa drivers, fixed session-resume so re-launching an app reconnects instead of killing the container, and maintains **`fenrir`** (Go, MIT) to control multiple distributed Wolf instances in Kubernetes.

## Verified 2026 Security Post-Mortems & Failure Modes

Four verified 2025–2026 security incidents in Sunshine and Moonlight provide high-signal engineering lessons for `id-caps`, `Launchpad`, and `Fleet`:

1. **`CVE-2026-32253` (Sunshine `< v2026.516.143833` — OpenSSL Verify Callback Auth Bypass)**: In `src/crypto.cpp`, a custom OpenSSL verification callback treated `X509_V_ERR_UNABLE_TO_GET_ISSUER_CERT_LOCALLY`, `X509_V_ERR_CERT_NOT_YET_VALID`, and `X509_V_ERR_CERT_HAS_EXPIRED` as success, permitting untrusted client certificates to pass authentication and reach protected HTTPS endpoints ([OX Radar `CVE-2026-32253`](https://www.ox.security/ox-radar/cve/CVE-2026-32253/)).
2. **`CVE-2026-111044` (Sunshine `2026.329.165800` to `< 2026.906.222525`, CVSS 7.6, CWE-863 — Revocation Bypass via Non-Canonical PEM)**: A paired client that had been **disabled** by an administrator could retain its private key and present a derived/re-encoded certificate that bypassed authorization checks due to inconsistent certificate parsing and non-canonical PEM comparisons ([SentinelOne `CVE-2026-111044`](https://www.sentinelone.com/vulnerability-database/cve-2026-111044/)). Mitigation required both upgrading to `v2026.906.222525+` and rotating the server certificate / unpairing rather than relying on Disable.
3. **`GHSA-fp6g-27w5-489j` (Sunshine `>= v0.19.0, <= v2026.906.222525`, patched in `v2026.914.233613` — Linux Capability Escalation)**: Untrusted GUI modules could execute with Sunshine's elevated Linux capabilities (commonly granted for KMS capture or `uinput` access) ([GitHub Advisory `GHSA-fp6g-27w5-489j`](https://github.com/SunshineStream/Sunshine/security/advisories/GHSA-fp6g-27w5-489j)). Earlier 2025 advisories (`GHSA-6p7j-5v8v-w45h`, `GHSA-39hj-fxvw-758m`, `GHSA-x97g-h2vp-g2c5`) similarly highlighted the blast radius of exposing a privileged host daemon's control/Web UI ([LizardByte Blog](https://app.lizardbyte.dev/blog/page5/)).
4. **Client-Side Security & Timing Bugs**: `moonlight-qt` also patched multiple 2026 CVEs (`CVE-2026-33546`, `CVE-2026-33547`, `CVE-2026-41210` noted in [`moonlight-qt` Releases](https://github.com/moonlight-stream/moonlight-qt/releases)), while `moonlight-android` disabled gamepad motion sensors by default on Android 12 to work around an OS crash and updated to **Android 16** target API with Android 16.1 keyboard capture ([`moonlight-android` Releases](https://github.com/moonlight-stream/moonlight-android/releases)).

## Benchmarks, Latency & Empirical vs. Author Claims

- **Verified Capabilities**: Moonlight supports up to **4K at 120 FPS HDR** with 7.1 Opus audio across H.264, HEVC, and AV1, with host process latency exposed in client performance stats ([Moonlight Google Play](https://play.google.com/store/apps/details?id=com.limelight&hl=en_US); [`moonlight-android` Releases](https://github.com/moonlight-stream/moonlight-android/releases)).
- **Hardware-Measured Protocol Bottleneck (Author-Reported)**: In `Moonlight-CivSwitch`'s `wasm2js` hardware investigation, high-bitrate streaming (40–80 Mbps) exposed IDR keyframe recovery stalls at 50 Mbps under FEC load, requiring pre-allocated owned packet buffers, word/paired Galois-Field lookup kernels, and a 13.5 ms pump budget at 80 Mbps ([`Moonlight-CivSwitch` README](https://github.com/XITRIX/Moonlight-CivSwitch/blob/master/tools/wasm2js/README.md)).
- **Speculation / Unverified Area**: No standardized, cross-host automated glass-to-glass latency benchmark comparing Sunshine `v2026.1202` (Vulkan encode + `wlroots` DMA-BUF), Wolf `v2026.12` (`gst-wayland-display` + NVENC/VA-API), and Apollo (`SudoVDA`) on identical 2026 hardware was located in primary sources; any latency budget for `roc-arcade` remote streaming must be measured empirically on target homelab hardware (e.g., Threadripper host → Android 16 client) against our local input-to-photon baseline.

## Concrete Relevance to `developing-today/code`

1. **`roc-arcade` (`#28437`) & Headless Cabinet Streaming**:
   - For lightweight 2D/fantasy-console `roc-arcade` titles, **local Wasm/native execution** remains strictly superior in latency and zero-infrastructure simplicity.
   - For heavy native SDL3/`wgpu` cabinets or remote playtesting of Linux-only builds from Android phones/handhelds, **Wolf + `gst-wayland-display` (MIT)** is the cleanest architectural match: headless, multi-tenant, Wayland-native, and Rust/Smithay-based—avoiding dummy plugs, physical monitor hijack, and GPL-3.0 contamination.
2. **`id-caps` & `Launchpad` Security Contracts**:
   - `CVE-2026-32253` and `CVE-2026-111044` reinforce two hard invariants for `id-caps` and `Launchpad` device pairing: **(i)** pin and revoke by **canonical DER/public-key hash** (never raw PEM string comparison), and **(ii)** never silently ignore X.509 expiry/issuer errors inside custom TLS verify callbacks.
   - `GHSA-fp6g-27w5-489j` reinforces strict **privilege separation**: keep `CAP_SYS_ADMIN` / KMS / `uinput` helpers in a minimal, non-GUI broker process (matching our `InputPlumber` / `uinput` daemon findings) rather than inside a process that loads Qt/Web/GUI modules.
   - Apollo's **tiered client permission model** (defaulting newly paired clients to read/view-only until explicitly granted `Launch` or `Input` capabilities) is a strong UX precedent for multi-device `Launchpad` / `roc-arcade` spectator vs. player sessions.
3. **Homelab, `Fleet`, `Super` & Nix/OCI Packaging**:
   - `games-on-whales/fenrir` (Go, MIT) + `wolf` (Fedora-based OCI containers) offers a direct reference blueprint for scheduling GPU-backed streaming sessions across Kubernetes/homelab nodes (`Fleet`), while `sunshine-kde-virtual-display`'s `do`/`undo` physical-display-first recovery invariant is a useful guardrail for any single-node desktop host.

## Primary Sources & References

- [Sunshine Changelog (`v2026.1202.204451`) — LizardByte Docs](https://docs.lizardbyte.dev/projects/sunshine/v2026.1202.204451/md_docs_2changelog.html)
- [Sunshine `v2026.914.233613` Release Notes — LizardByte](https://app.lizardbyte.dev/2026-09-14-v2026.914.233613/)
- [Sunshine `v2026.906.222525` Release Notes — LizardByte](https://app.lizardbyte.dev/2026-09-06-v2026.906.222525/?lng=en-US)
- [LizardByte Blog Archive (2025 Security Releases)](https://app.lizardbyte.dev/blog/page5/)
- [GHSA-fp6g-27w5-489j: Untrusted GUI Modules Execute with Sunshine Linux Capabilities](https://github.com/SunshineStream/Sunshine/security/advisories/GHSA-fp6g-27w5-489j)
- [CVE-2026-111044: Sunshine Non-Canonical PEM Revocation Bypass — SentinelOne](https://www.sentinelone.com/vulnerability-database/cve-2026-111044/)
- [CVE-2026-32253: Sunshine OpenSSL Verify Callback Auth Bypass — OX Radar](https://www.ox.security/ox-radar/cve/CVE-2026-32253/)
- [Games on Whales — GitHub Organization (`wolf`, `gst-wayland-display`, `inputtino`, `fenrir`)](https://github.com/games-on-whales)
- [Games on Whales `wolf` Releases (`v2026.11`–`v2026.12`)](https://github.com/games-on-whales/wolf/releases)
- [ClassicOldSong/Apollo (SudoVDA & Client Permissions)](https://github.com/ClassicOldSong/Apollo)
- [ClassicOldSong/Apollo Releases (`v0.3.x`–`v0.4.7-alpha.1`)](https://github.com/ClassicOldSong/Apollo/releases)
- [`sunshine-kde-virtual-display` (Userspace KDE Plasma 6 Wayland Virtual Display)](https://github.com/jhonsnake/sunshine-kde-virtual-display)
- [`moonlight-stream/moonlight-common-c` (GPL-3.0 Protocol Core)](https://github.com/moonlight-stream/moonlight-common-c)
- [`moonlight-stream/moonlight-android` Releases](https://github.com/moonlight-stream/moonlight-android/releases)
- [`moonlight-stream/moonlight-qt` Releases](https://github.com/moonlight-stream/moonlight-qt/releases)
- [`Moonlight-CivSwitch` Emscripten/`wasm2js` Technical Notes](https://github.com/XITRIX/Moonlight-CivSwitch/blob/master/tools/wasm2js/README.md)
