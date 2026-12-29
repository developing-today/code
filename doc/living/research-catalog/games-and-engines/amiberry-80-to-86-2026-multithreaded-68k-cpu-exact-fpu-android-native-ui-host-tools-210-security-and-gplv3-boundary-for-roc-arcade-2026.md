# Amiberry 8.0 to 8.6.0 (Mar–Dec 2026) & Host-Tools 2.10: Multi-Threaded 68k CPU/Chipset Split, 80-Bit Exact FPU, Native Android UI, Guest-to-Host Security, and GPL-3.0 Lessons for ROC Arcade

- **Category**: Games & Engines — Retro Computer/Arcade Emulation, JIT & FPU Precision, Multi-Platform UI Divergence, Guest-to-Host Sandboxing, and Packaging Provenance
- **Status**: Living Research Reference (Verified December 2026)
- **Program Alignment**: ROC Arcade Catalog (`#28437`), Research Library (`#20785`), `doc/roc-arcade-program/`
- **Primary Upstream**: [Amiberry](https://amiberry.com/) ([`BlitterStudio/amiberry`](https://github.com/BlitterStudio/amiberry), `8.0.0` Mar 2026 through `8.6.0` Dec 18, 2026; **GPL-3.0**) and [Host-Tools](https://github.com/BlitterStudio/host-tools/releases) (`2.10`, Nov 20, 2026; **GPL-3.0**)
- **Last Verified**: 2026-12-27

## 1. Executive Summary & Relevance to ROC Arcade (`#28437`)

Amiberry is a cross-platform Amiga emulator built on the WinUAE emulation core and led by Dimitris Panokostas (`midwan`), targeting 64-bit ARM64, x86-64, RISC-V, and LoongArch64 hosts across Linux, macOS, Windows, Android, iOS, FreeBSD, and Haiku, plus a Libretro core ([Amiberry homepage](https://amiberry.com/), [Amiberry Releases](https://github.com/BlitterStudio/amiberry/releases)). Across calendar year 2026 (`8.0.0` in March through `8.6.0` on December 18, 2026), Amiberry executed five architectural transitions that directly inform how `developing-today/code` designs ROC Arcade (`#28437`), `Launchpad`, `id`, and `Super`:

1. **Selective multi-threading preserves determinism boundaries (`8.6.0`)**: Moving 68020–68060 "fastest possible" CPU execution onto its own thread (`cpu_threaded`) while keeping the custom chipset on the main thread cuts idle CPU load and improves throughput, **while deliberately keeping 68000/010, real-speed, cycle-exact, beam-racing, PPC, and freezer-cartridge modes single-threaded** so cycle-accurate timing is never corrupted by cross-thread jitter ([Amiberry Releases](https://github.com/BlitterStudio/amiberry/releases), [Amigatronics 8.6.0 analysis](https://amigatronics.com/2026/12/21/en-amiberry-8-6-threaded-cpu/)).
2. **Numeric precision cannot be hand-waved on ARM64 (`8.6.0`)**: Replacing 80-bit 68881/68882/68040/68060 extended-precision floating point with 64-bit host doubles broke real-world 3D ports (such as MiniGL titles where player weapons vanished); compiling common 80-bit `Exact` FPU instructions directly in the ARM64 JIT recovered both correctness and speed (`~13` to `>90` MIPS on Raspberry Pi 5, project-reported) ([Amiberry Releases](https://github.com/BlitterStudio/amiberry/releases), [r/amiga 8.6.0 thread](https://www.reddit.com/r/amiga/comments/1yo7i8z/amiberry_860_released_the_amiga_cpu_on_its_own/)).
3. **Dear ImGui hits a hard UX ceiling on mobile (`8.6.0`)**: Amiberry **completely removed Dear ImGui from its Android app** (`#2648`, `#2660`) in favor of native Android screens (machine/media library, page-based editor, thumbnail savestate menu, on-screen keyboard, and two-panel tablet/Chromebook/TV layouts), while also prototyping an experimental WinUI 3 native Windows 11 interface (`#2746`) ([Amiberry Releases](https://github.com/BlitterStudio/amiberry/releases), [Amiberry Wiki History](https://github.com/BlitterStudio/amiberry/wiki/_history)).
4. **Guest-to-host bridges are high-severity attack surfaces (`Host-Tools 2.10`)**: Real-world patches in November 2026 fixed guest-triggered path traversal (`host-download` via `OUT:file`), Windows command injection (`host-run` via `x&calc.exe`), a config buffer overflow (`amiberry#2732`), and login-shell breakage on `fish` (`amiberry#2731`) ([Host-Tools Releases](https://github.com/BlitterStudio/host-tools/releases)).
5. **License hygiene & immutable distribution (`8.5.0`–`8.6.0`)**: Amiberry unbundled third-party closed/unclear binaries (WHDLoad, JST, SKick RTB, `AmiQuit`), replaced non-free `LHa for UNIX` with ISC-licensed `Lhasa 0.6.0` with per-member CRC validation (`#2558`), shipped `amiberry-<tag>-third-party-sources.tar.xz` for macOS GPL/LGPL compliance (`#2556`), signed Windows releases via Certum/SignPath, and added `.zsync`-enabled AppImages with notify-only update checks ([Amiberry Releases](https://github.com/BlitterStudio/amiberry/releases), [Amiberry Linux Packages](https://amiberry.com/linux-packages.html)).

## 2. 2026 Release Arc: `8.0.0` through `8.6.0`

Primary sources: [Amiberry GitHub Releases](https://github.com/BlitterStudio/amiberry/releases), [Amiberry Wiki History](https://github.com/BlitterStudio/amiberry/wiki/_history), [mac-emu.net Amiberry changelog summary](https://mac-emu.net/en/emulators/amiberry), and [Amigatronics 8.6.0 review](https://amigatronics.com/2026/12/21/en-amiberry-8-6-threaded-cpu/).

| Release             | Date (2026)     | Key Architectural, Platform & Licensing Milestones                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| :------------------ | :-------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`8.0.0`**         | Mar 2026        | New SDL3 + Dear ImGui architectural generation across desktop and embedded ARM64 targets.                                                                                                                                                                                                                                                                                                                                                                                                                                |
| **`8.1.3`–`8.1.6`** | Mar 30 – May 9  | Native JSON game database with XML fallback (`8.1.3`); multi-threaded Vulkan rendering with dedicated queue (`8.1.4`); 80-bit Softfloat FPU mode and ImGui virtual keyboard (`8.1.5`); RTG zero-copy enabled by default and native **Windows ARM64** installer/JIT support (`8.1.6`).                                                                                                                                                                                                                                    |
| **`8.2.0`–`8.2.2`** | Jun 12 – Jun 19 | Frame-timing performance monitor and Quickstart "Compatibility vs CPU power required" slider (`8.2.0`); UAE MHI MP3 offload and UAESND audio recording (`8.2.1`, Host-Tools `2.5`); QEMU-UAE PPC plugin `v11.0.1-amiberry.3`; accelerator flash/NVRAM moved out of ROM directory (`8.2.2`).                                                                                                                                                                                                                              |
| **`8.3.0`**         | Aug 5           | ZZ9000 RTG emulation and RP9 configuration package support; macOS `bsdsocket` and native cursor/Magic Mouse fixes.                                                                                                                                                                                                                                                                                                                                                                                                       |
| **`8.5.0`**         | Oct 27–28       | Major license/supply-chain overhaul (`#2540`, `#2549`, `#2550`, `#2552`, `#2554`, `#2556`, `#2557`, `#2558`): unbundled WHDLoad/JST/SKick RTB (SHA-256 verified Aminet fetch), replaced `AmiQuit` with GPL-3 `host-quit`, migrated LhA to ISC `Lhasa 0.6.0` with CRC checks, removed dead PearPC code, added macOS `third-party-sources.tar.xz`, and shipped `x86_64`/`aarch64` Linux AppImages with `.zsync` and binary-relative paths (`#2478`, `#2479`).                                                              |
| **`8.6.0`**         | Dec 18          | Multi-threaded 68020–68060 CPU (`cpu_threaded`, `#2641`), 80-bit `Exact` FPU with ARM64 JIT compilation (`#2643`, `#2708`, `#2718`), hardware-calibrated 68EC020 A1200 cycle-exact timing (`#2702`, `#2714`), 86Box bridgeboard/RTG migration (`#2599`), ZZ9000 firmware `3.0.0-rc1` (`#2841`), **native Android UI removing ImGui** (`#2648`, `#2660`), experimental WinUI 3 Windows 11 UI (`#2746`), EL10/AlmaLinux 10 & source RPMs (`#2861`), Certum Windows signing, and **32-bit host support dropped** (`#2624`). |

## 3. Core Architecture: Selective Multi-Threading, 80-Bit FPU & Cycle Calibration

### 3.1 Multi-Threaded CPU vs. Chipset Split (`cpu_threaded`)

Historically, Amiberry ran the emulated 68k CPU, Amiga custom chipset (Agnus/Denise/Paula), audio, and video on a single thread—an architecture shared with classic WinUAE—though Amiberry pioneered multi-threaded Denise earlier to survive low-clock Raspberry Pi SBCs ([r/amiga 8.6.0 thread](https://www.reddit.com/r/amiga/comments/1yo7i8z/amiberry_860_released_the_amiga_cpu_on_its_own/)). In `8.6.0` (`#2641`, `#2768`, `#2769`, `#2772`, `#2816`):

- **When enabled**: Hosts with `>= 2` CPU cores running 68020–68060 configurations at `"fastest possible"` CPU speed run the emulated CPU (both interpreter and JIT) on a dedicated thread while the custom chipset stays on the main thread.
- **When forcibly single-threaded**: 68000/68010 configurations, real or approximate CPU speeds, cycle-exact modes, beam racing, PowerPC emulation, and freezer cartridges stay single-threaded to avoid synchronization races against tight chipset/DMA timings. (Wiki revision `d912d60` notes that GDB server and IPC/MCP monitor commands were subsequently updated to work with the threaded CPU as well.)
- **Observed trade-off (project/reviewer reported)**: Idle Workbench host CPU usage drops from nearly a full core to slightly over half a core, while workloads requiring bus-cycle lockstep pay zero multi-threading synchronization overhead because they stay on the deterministic single-threaded path.

### 3.2 80-Bit Extended Precision FPU & ARM64 JIT Benchmarks

Motorola 68881/68882 coprocessors and integrated 68040/68060 FPUs use **80-bit extended precision** (`long double` on x87, absent in hardware on ARM64). Amiberry `8.6.0` exposes three explicit FPU modes (`#2643`, `#2708`, `#2718`):

- **`Host`**: 64-bit host `double` arithmetic (fastest, loses extended mantissa/exponent precision).
- **`Exact`**: Full 80-bit extended precision; on ARM64, the JIT now compiles common FPU instructions directly in `Exact` mode instead of trapping to slow software helpers.
- **`Automatic`**: Selects `Exact` unless JIT FPU is active.

**Project-reported `8.6.0` performance measurements** ([Amiberry Releases](https://github.com/BlitterStudio/amiberry/releases), [Amigatronics](https://amigatronics.com/2026/12/21/en-amiberry-8-6-threaded-cpu/)):

| Benchmark / Scenario                     | Hardware         | Project-Reported Result                  | Verification Status                 |
| :--------------------------------------- | :--------------- | :--------------------------------------- | :---------------------------------- |
| 68040 / 68020 interpreter throughput     | Ryzen 9 9950X    | `+67%` (68040), `+25%` (68020)           | Project-reported (`#2759`, `#2765`) |
| 68040 / 68020 interpreter throughput     | Raspberry Pi 500 | `+37%` (68040), `+19%` (68020)           | Project-reported                    |
| Cycle-exact AGA A1200 title              | Raspberry Pi 4   | `41 FPS -> 49 FPS`                       | Project-reported                    |
| `Exact` FPU + ARM64 JIT calculation loop | Raspberry Pi 5   | `~13 MIPS -> >90 MIPS`                   | Project-reported                    |
| x86-64 JIT with Picasso II/IV RTG        | x86-64 host      | Fixed `>20x` SysInfo slowdown regression | Project-reported (`#2874`, `#2876`) |

_Distinction_: All figures above are upstream-reported release benchmarks rather than independent third-party lab replications; treat them as directional engineering evidence until reproduced on target hardware.

### 3.3 Hardware-Measured 68020 Timing & Modern Expansion Hardware

- **68EC020 A1200 calibration (`#2702`, `#2714`)**: Register loops and Chip RAM reads/writes under active bitplane DMA were measured against a physical Amiga 1200 (68EC020) and corrected—mirroring the hardware-test-suite rigor seen in `./ares-v144-to-v148-2025-2026-refresh-sdl3-default-chd-cpp20-parallel-rdp-and-windows-arm64-preservation-2026.md`.
- **86Box bridgeboard/RTG migration (`#2599`)**: Replaced legacy PCem code with **86Box** for x86 bridgeboards, ATonce, DraCo, and PC-chip RTG cards (Cirrus, S3, ET4000, Matrox, Voodoo, Permedia), aligning with upstream WinUAE.
- **ZZ9000 firmware `3.0.0-rc1` (`#2841`)**: Emulates MNT ZZ9000 SDK offload services—DEFLATE/LZMA/LHA decompression, crypto offload, MPEG Transport Stream & DVD subpicture playback, AHI hardware voice mixing, WHDLoad compressed CD audio, and Zorro II picture-in-picture + direct PCM playback.

## 4. Platform UI Divergence: Dropping ImGui on Android, WinUI 3, SDL3 & Libretro

Amiberry's 2026 UI trajectory is one of the clearest real-world case studies of **immediate-mode desktop UI failing on mobile touch/TV form factors**:

- **Desktop (Linux, macOS, Windows, FreeBSD, Haiku)**: Ships **Dear ImGui** over SDL3 (navigable by mouse or gamepad, with GLSL shaders, `.glslp` presets, and custom CRT bezels), while testing an experimental **WinUI 3 native Windows 11 UI** (`#2746`, unsigned CI artifacts) to evaluate native OS chrome.
- **Android (`8.6.0`, `#2648`, `#2660`)**: **Dear ImGui was removed completely** from the Android APK. The app now boots into a native Android Library (machines, media, Kickstart ROMs), page-based machine editor, native in-game overlay menu (drives, savestates with thumbnails, on-screen Amiga keyboard), and two-panel layouts for tablets, Chromebooks, and Android TV. Distributed via closed testing on Google Play (Ko-fi members first, planned paid public release; source remains buildable under GPL-3.0).
- **iOS / iPadOS**: Native app in TestFlight (Ko-fi members), sharing the native library/menu model with MP3 CD audio, CD32 FMV, and compressed CHD support.
- **Libretro core**: Maintained alongside the standalone app (`STATIC_LINKING` build `#2628`, Internal VSync `#2629`), letting frontends like RetroArch embed the core without Amiberry's standalone UI (compare `./libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md`).

## 5. Host-Tools `2.10`: Guest-to-Host Bridge & Real-World Security Failure Modes

Amiberry pairs its emulator with [Host-Tools](https://github.com/BlitterStudio/host-tools/releases) (`2.10`, Nov 20, 2026)—a suite of m68k AmigaOS 3 CLI utilities (`host-copy`, `host-say`, `host-config`, `host-disk`, `host-run`, `host-shell`, `host-multiview`, `host-edit`, `host-notify`, `host-quit`) that invoke host OS operations when Amiberry's **Native Code execution** bridge is enabled.

The `2.10` release notes document **five concrete security and reliability failure modes** that directly mirror risks in any ROC Arcade / `id` host-capability bridge:

1. **Path traversal via device-qualified URLs (`host-download`)**: A URL ending in `OUT:file` could previously write outside the intended destination directory; additionally, servers rejecting `HEAD` requests corrupted the start of downloaded files.
2. **OS command injection (`host-run` on Windows)**: Passing shell metacharacters such as `x&calc.exe` to a batch-file target could execute an arbitrary second command on the host.
3. **Host-side buffer overflow (`host-config`, `amiberry#2732`)**: Overlong guest-supplied config values could overflow a host buffer.
4. **Non-POSIX login shell breakage (`amiberry#2731`)**: Host helper scripts broke when the host user's login shell was `fish`; fixed by explicitly executing with system `sh`.
5. **Guest stack exhaustion vs. re-entrancy**: Reducing guest CLI stack frames from `~8 KB` to a small fixed frame avoided crashes on minimal Amiga Shell stacks, but relied on static writable buffers—making the tools non-resident-safe.

**Design takeaway**: Any guest-to-host capability bridge (whether Amiberry Native Code, WASI, or ROC Arcade host effects) **must** default to disabled/deny-by-default, use argv-array execution (never shell interpolation), canonicalize and jail all paths against a capability root, enforce strict length bounds on IPC payloads, and never inherit the user's interactive login shell.

## 6. Licensing, Supply-Chain Provenance & Distribution Architecture

### 6.1 Strict GPL-3.0 Boundary & `8.5.0` License Audit

Amiberry is licensed under **[GPL-3.0](https://github.com/BlitterStudio/amiberry/blob/master/LICENSE)** (with UAE portability headers and `vm.cpp` rewritten under `GPL-3.0-or-later` in `#2552`, and `mt32emu` distributed under `GPL-3.0-or-later` via LGPL-2.1 §3 in `#2557`). Its `8.5.0` release is a model open-source license and supply-chain cleanup:

- **Unbundling non-free/unlicensed binaries (`#2540`, `#2549`, `#2550`)**: Removed bundled WHDLoad, JST, SKick RTB files, and unlicensed `AmiQuit`. `--download-whdboot` now fetches WHDLoad from `whdload.de` and SKick RTB once from Aminet `util/boot/skick346.lha` verified against a **fixed SHA-256**, replacing installed files only after LhA header size + CRC checks pass, and refusing to start downloads while a machine runs unpaused.
- **Parser replacement for memory safety + licensing (`#2558`)**: Replaced non-free `LHa for UNIX` (which crashed on truncated/corrupt `-lh5-`/`-lh6-`/`-lh7-` archives) with ISC-licensed `Lhasa 0.6.0` with per-member CRC validation and `0xff` path-separator normalization.
- **Corresponding source compliance (`#2556`)**: Every release publishes `amiberry-<tag>-third-party-sources.tar.xz` containing exact Homebrew-checksummed sources for GPL/LGPL libraries bundled in the macOS release (FFmpeg, x264, x265, LAME, mpg123, libmpeg2, libserialport), listed in `SHA256SUMS`.

**Boundary rule for `developing-today/code`**: Never copy Amiberry, WinUAE, or Host-Tools GPL-3.0 source code into permissively licensed ROC Arcade, `id`, `Launchpad`, or `Super` crates. Study its architectural invariants, packaging patterns, and security post-mortems strictly as black-box references.

### 6.2 Packaging, Code Signing & Update Safety

- **Signing**: Windows binaries are signed with a Certum open-source code-signing certificate (migrated from SignPath in `8.6.0`; [code-signing policy](https://amiberry.com/code-signing-policy))—a strong baseline against release-hijack threats analyzed in `./cemu-24-to-26-and-may-2026-github-release-supply-chain-compromise-wii-u-emulation-and-immutable-binary-lessons-2026.md`.
- **Portable Linux AppImages (`#2478`, `#2479`)**: `x86_64` and `aarch64` AppImages (`glibc >= 2.35`) ship with `.zsync` delta-update metadata, binary-relative resource resolution, and an explicit `<AppImage>.home` sibling directory for portable side-by-side installs. Critically, Amiberry's built-in Linux updater is **notify-only** and verifies downloads by SHA-256 rather than silently self-overwriting binaries ([Linux Packages](https://amiberry.com/linux-packages.html)).
- **Private library isolation**: `.deb`/`.rpm` packages isolate private libraries (`CAPSImage`, `FloppyBridge`, `QEMU-UAE`, and bundled `SDL3`/`SDL3_image` on older Debian 12 / Ubuntu 22.04–24.04) under `/usr/lib64/amiberry` or distro-private paths while deferring to system SDL3 on newer distros.

## 7. Concrete Recommendations for ROC Arcade (`#28437`), `Launchpad`, `id` & `Super`

1. **Adopt an explicit deterministic vs. throughput execution mode split**: Like Amiberry's `cpu_threaded` guard, ROC Arcade cartridges that opt into deterministic lockstep/rollback or cycle-exact replay must lock simulation onto a single deterministic stepper thread, while non-deterministic or rendering/audio-decode pipelines can offload to worker threads.
2. **Never use desktop immediate-mode UI as the final Android/TV shell for `Launchpad` / ROC Arcade**: Amiberry's `8.6.0` removal of Dear ImGui on Android confirms that touch ergonomics, TV D-pad focus, virtual keyboards, and thumbnail savestate browsers demand native Android UI (or purpose-built touch/TV shells) while keeping lightweight immediate-mode overlays optional for desktop/debug builds.
3. **Enforce strict capability hygiene on all guest-to-host bridges**: Mirror the `Host-Tools 2.10` post-mortem in `id` and ROC Arcade hosts—ban shell interpolation (`sh -c` / `cmd.exe`), validate archive member CRCs and path separators before extraction, pin external bootstrap assets by SHA-256, and refuse background asset mutations while a cartridge is actively executing unpaused.
4. **Ship binary-relative portable bundles + notify-only SHA-256/zsync updates**: Adopt Amiberry's `<bundle>.home` portable convention, Certum/Sigstore artifact signing, and corresponding third-party source tarballs whenever distributing desktop/Linux/macOS host builds via Nix or GitHub Releases.

## 8. Cross-Links & Related Research

- [DOSBox Staging `0.81`–`0.83.1` (CRT, VRR & Fixed-Cycle Emulation)](./dosbox-staging-081-to-0831-2024-2026-crt-colour-vrr-presentation-nuked-sc55-clap-and-fixed-cycles-for-roc-arcade-2026.md)
- [ares `v144`–`v148` (SDL3 Default, CHD & Windows ARM64 Preservation)](./ares-v144-to-v148-2025-2026-refresh-sdl3-default-chd-cpp20-parallel-rdp-and-windows-arm64-preservation-2026.md)
- [PPSSPP `1.19`–`2.0.2` (IR JIT, SDL3, Metal & Android 17)](./ppsspp-119-to-202-2025-2026-xmb-lle-ir-jit-sdl3-metal-oboe-android-17-and-ad-hoc-relay-2026.md)
- [SDL3 `3.4` (`SDL_GPU`, App Callbacks, Android & Wasm Hosts)](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
- [Libretro & RetroArch Core ABI (Serialization Quirks & Run-Ahead)](./libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md)
- [Cemu `2.4`–`2.6` & May 2026 Supply-Chain Compromise Lessons](./cemu-24-to-26-and-may-2026-github-release-supply-chain-compromise-wii-u-emulation-and-immutable-binary-lessons-2026.md)
- [OpenTTD `15.0`–`16.0` (Deterministic Sandboxes, Lockstep Replay & Mobile Bus Factor)](./openttd-150-to-160-dec-2026-newgrf-bytecode-badges-squirrel-opcode-sandbox-lockstep-desync-replay-and-bananas-for-roc-arcade-2026.md)

## 9. Primary Sources

- [Amiberry Official Website](https://amiberry.com/) — platform support, Android/iOS/Windows/Linux distribution, and feature overview.
- [BlitterStudio/amiberry GitHub Repository](https://github.com/BlitterStudio/amiberry) & [GPL-3.0 `LICENSE`](https://github.com/BlitterStudio/amiberry/blob/master/LICENSE).
- [BlitterStudio/amiberry Releases (`v8.5.0`, `v8.6.0`, Dec 18, 2026)](https://github.com/BlitterStudio/amiberry/releases).
- [BlitterStudio/amiberry Wiki History](https://github.com/BlitterStudio/amiberry/wiki/_history) — Android native UI (`#2660`), FPU/CPU threading (`#2641`, `#2643`), Libretro `STATIC_LINKING` (`#2628`), and EL10/Windows 11 docs.
- [BlitterStudio/host-tools Releases (`2.10`, Nov 20, 2026)](https://github.com/BlitterStudio/host-tools/releases) — guest-to-host CLI tools and security fixes (`host-download`, `host-run`, `host-config`, `amiberry#2731`, `amiberry#2732`).
- [Amiberry Linux Packages & AppImage Guide](https://amiberry.com/linux-packages.html) — private library paths, `.zsync`, `.AppImage.home`, and EL10 source RPMs.
- [Amigatronics — Amiberry 8.6.0 Threaded CPU & 80-bit FPU Review (Dec 21, 2026)](https://amigatronics.com/2026/12/21/en-amiberry-8-6-threaded-cpu/).
- [mac-emu.net — Amiberry Version History (`8.1.3`–`8.6.0`)](https://mac-emu.net/en/emulators/amiberry).
