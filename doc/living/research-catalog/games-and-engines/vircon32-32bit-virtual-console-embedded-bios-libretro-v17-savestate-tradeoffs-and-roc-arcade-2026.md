# Vircon32 Virtual Console Architecture, Embedded BIOS v1.2, Libretro Core v1.7 Savestate Trade-Offs, and ROC Arcade Lessons (Late 2026)

- **Catalog Lane:** Games & Engines (`lane1-b070`)
- **Status:** Living research reference (late-December 2026 audit)
- **Tracking:** `Refs #20785`, ROC Arcade Catalog (`#28437`)
- **Scope:** Architecture, frozen-spec governance, command-driven GPU/SPU boundaries, 1 MB memory-card persistence, Libretro core `v1.7` savestate/rewind design trade-offs, and direct lessons for `doc/roc-arcade-program/` and `developing-today/code`.

## Executive Summary

[Vircon32](https://www.vircon32.com/) occupies a distinct design point in the fantasy-console ecosystem: rather than an 8-bit/16-bit pixel-memory toy or a fantasy workstation OS, it specifies a **frozen, 32-bit, 2D-only virtual console** ("PSX-era 2D without 3D") intended to remain permanently backward-compatible across software emulators, handheld front-ends, and potential hardware implementations ([Vircon32 FAQ](https://www.vircon32.com/faq.html), [Vircon32 Specification](https://www.vircon32.com/specs.html)).

Four concrete engineering choices make Vircon32 directly instructive for **ROC Arcade (`#28437`)**:

1. **Command-Driven GPU/SPU Isolation (Zero Direct VRAM/Audio-RAM Access):** Vircon32 forbids direct guest writes to framebuffer pixels or audio sample memory; games issue high-level drawing commands over texture regions (`video.h`) and sample-channel commands (`audio.h`) ([Vircon32 FAQ](https://www.vircon32.com/faq.html), [Vircon32 C API](https://www.vircon32.com/api.html)). This maps naturally onto pure/managed Roc host-platform boundaries where the host owns the GPU/audio buffers.
2. **Embedded BIOS & Zero-Friction Core Packaging (`libretro-vircon32 v1.7`):** The official [vircon32-libretro](https://github.com/vircon32/vircon32-libretro) core (updated to **`v1.7`** in late 2026 across Batocera, AmberELEC, ArkOS, EmuELEC, Android, iOS, Switch, and Raspberry Pi 4/5) **embeds the Standard Vircon32 BIOS v1.2 directly inside the core** while still permitting an override (`Vircon32Bios.v32`) in the system directory ([Vircon32 RetroArch page](https://www.vircon32.com/retroarch.html), [Batocera Changelog](https://github.com/batocera-linux/batocera.linux/blob/master/batocera-Changelog.md?plain=1)).
3. **Intentional Framebuffer Exclusion in Savestates for 60 FPS Rewind:** To keep per-frame savestates small and fast enough for RetroArch rewinding, `vircon32-libretro` intentionally **omits screen contents from savestates** ([vircon32-libretro README](https://github.com/vircon32/vircon32-libretro)). Games that redraw every frame rewind seamlessly, whereas static puzzle games that only redraw on input appear visually stale upon state-load until a button is pressed—a crisp architectural lesson for ROC Arcade's host-redraw contract.
4. **Permissive Dual Licensing & Frozen Hardware Contract:** Software is licensed under **3-Clause BSD** and assets/docs under **CC BY 4.0** ([vircon32/ComputerSoftware](https://github.com/vircon32/ComputerSoftware)), with a strict policy of **no future spec extensions** unless major design flaws are found ([Vircon32 FAQ](https://www.vircon32.com/faq.html)).

## Vircon32 Hardware Contract vs. Sibling Fantasy Consoles

| Attribute               | Vircon32 (Frozen 32-Bit Spec)                                                               | WASM-4                            | Picotron (Beta 0.3)                | ROC Arcade Design Implication                                                                                                                    |
| :---------------------- | :------------------------------------------------------------------------------------------ | :-------------------------------- | :--------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------- |
| **CPU & Word Size**     | 15 MHz 32-bit, 1 instr/cycle, float support                                                 | Wasm32 host-driven 60 Hz          | Lua 5.4, 8 MIPS budget             | Predictable 1-instr/cycle timing lets low-power ARM/Pi 4 hosts run full speed ([Vircon32 Home](https://www.vircon32.com/))                       |
| **RAM Model**           | 16 MB RAM (32-bit word granularity)                                                         | 64 KB linear memory               | 64-bit workstation RAM             | Word-addressed 32-bit granularity simplifies VM implementation at the cost of memory density ([Vircon32 FAQ](https://www.vircon32.com/faq.html)) |
| **Display & GPU**       | **640×360 (16:9)** true color; 2D rotation/scaling/alpha; **no direct VRAM access**         | 160×160, 4-color MMIO framebuffer | 480×270, 64-color                  | Command-only 2D GPU cleanly decouples game logic from OpenGL/GLES/wgpu backends                                                                  |
| **Audio (SPU)**         | **16 sample-based CD-quality stereo channels**; no direct sample RAM access                 | 4-channel synth                   | PFX6416 synth                      | Sample-based channel API avoids per-sample callback jitter in guest code                                                                         |
| **Cartridge & Saves**   | Single-file `.v32` ROM up to **2.5 GB**; **1 MB memory cards** (`game_signature` `int[20]`) | 64 KB `.wasm` + 1 KB disk         | 256 KB `.p64.png` + POD filesystem | Explicit memory-card signature headers prevent cross-cartridge save corruption ([memcard.h](https://www.vircon32.com/api/memcard.html))          |
| **Controls & Netplay**  | 4 gamepads (D-Pad + 6 buttons + Start); **no native networking**                            | 4 gamepads + built-in rollback    | Keyboard/mouse/gamepad             | Closed offline console keeps spec simple; netplay requires host-level determinism (untested in `vircon32-libretro`)                              |
| **Toolchain & License** | C subset, ASM (`v32as`), community C++ (`v32cxx`) & Lua; **BSD-3-Clause / CC BY 4.0**       | Any Wasm32 lang (Rust/Zig/C/Roc)  | Lua 5.4 (proprietary)              | Permissive BSD-3 + CC BY 4.0 + public test ROMs enable clean-room host validation ([Test ROMs](https://www.vircon32.com/testroms.html))          |

## Deep Technical Audit

### 1. Command-Driven Graphics/Audio & Its Consequence for Savestates

Because Vircon32's GPU and SPU expose **no direct pixel or audio-buffer memory**, games interact solely through standardized C/ASM register and command APIs (`video.h` texture regions, blending modes, transform parameters; `audio.h` channel state and playback commands) ([Vircon32 C API](https://www.vircon32.com/api.html)).

In [vircon32-libretro](https://github.com/vircon32/vircon32-libretro), this produces an instructive trade-off:

- **Rewind Budget:** Saving and restoring a 640×360×32bpp GPU framebuffer (~921 KB uncompressed per frame) would inflate rewind buffers and add GPU readback stalls. The core deliberately excludes screen contents from savestates so 60 FPS rewinding remains viable on embedded hardware.
- **Dirty-Redraw Edge Case:** Games that only issue draw calls on input events (e.g., turn-based puzzle games) display the pre-load screen immediately after loading a savestate until the player presses a button.
- **Takeaway for ROC Arcade:** If a ROC Arcade host supports rewind or instant savestate loads without serializing GPU framebuffers, the host contract should **mandate a pure `render(state)` pass on every state restore** (which is automatic in Roc's functional `Model -> DrawList` architecture!).

### 2. Cross-Platform GPU Backends, Android & Embedded Targets

[vircon32-libretro](https://github.com/vircon32/vircon32-libretro) targets OpenGL 3.0+ on desktop and OpenGL ES 2.0/3.0 on mobile/SBCs:

- **Android:** CMake cross-builds automatically select OpenGL ES 3.0 (`vircon32_libretro.so` under RetroArch on Android phones and handhelds).
- **Raspberry Pi 4 / Embedded Linux:** Building without `-DENABLE_OPENGLES3=1` compiles cleanly but **fails at runtime** on Pi 4—a concrete reminder to enforce explicit GLES/wgpu backend feature checks in CI for ARM Linux targets.
- **Web / Browser Play:** Community builds compile Vircon32 games to browser-playable compilations (keyboard required; touch controls not built in) ([Vircon32 Home](https://www.vircon32.com/)).
- **RetroAchievements Ready:** The Libretro core exposes memory layouts compatible with RetroAchievements, and Vircon32's 9-part specification + dedicated [Test ROMs](https://www.vircon32.com/testroms.html) provide a clean conformance suite for third-party emulators.

### 3. Ecosystem Health & Late-2026 Activity

Vircon32 remains actively maintained in late 2026:

- [vircon32/ComputerSoftware](https://github.com/vircon32/ComputerSoftware) landed BSD desktop/dev-tool support and integrated the `v32as` assembler submodule into `ExtendedDevTools` in late December 2026.
- `vircon32-libretro` reached **`v1.7`**, integrated into Batocera's late-2026 builds alongside AmberELEC, ArkOS, and EmuELEC ([Batocera Changelog](https://github.com/batocera-linux/batocera.linux/blob/master/batocera-Changelog.md?plain=1)).
- Community tooling extends beyond the official C subset compiler—for example, [wedge1020/v32cxx](https://github.com/wedge1020/v32cxx) transpiles C++ into Vircon32 C, and new community games (including 4-player arcade titles and pseudo-3D/DOOM ports) continued shipping through late 2026 ([Vircon32 Games](https://www.vircon32.com/games.html)).

## Actionable Lessons for ROC Arcade (`#28437`)

1. **Enforce Pure `render(model)` on Savestate Restore:** Vircon32's stale-framebuffer savestate quirk proves why ROC Arcade's host ABI should never rely on retained-mode framebuffer persistence across savestate/rewind boundaries—always re-invoke the cartridge's pure draw pass after deserializing `Model`.
2. **Embed Default Runtime/BIOS Assets in the Host Binary:** Following `vircon32-libretro`'s embedded Standard BIOS v1.2 pattern (with an optional local override path), ROC Arcade hosts should bundle default fonts, palettes, and boot shims directly into the host executable so cartridges run zero-config out of the box.
3. **Adopt Signature-Tagged Save Slots (`game_signature`):** Vircon32's 1 MB memory card API pairs raw save storage with a fixed `game_signature` (`int[20]`). ROC Arcade should standardize a deterministic cartridge-ID + schema-version header on all persistent save blobs.
4. **Ship Public Conformance Test Cartridges:** Mirror Vircon32's `Test ROMs` suite with a minimal ROC Arcade conformance cartridge set (input, fixed-timestep determinism, audio channel stress, texture transforms, save-slot roundtrip) to validate every host backend (desktop, Android, Wasm).

## Related Research Catalog Entries

- [Picotron 0.3.0 Fantasy Workstation: PFX6416, POD & 8 MIPS Contract (2026)](./picotron-030-fantasy-workstation-pfx6416-pod-and-8mips-contract-2026.md)
- [TIC-80 1.4.1: WebGPU Player, Sokol Wasm, PCM Channel & Zig 0.17 (2026)](./tic-80-141-webgpu-player-sokol-wasm-pcm-channel-and-zig-017-2026.md)
- [WASM-4 & Firefly Zero (2025–2026): WebAssembly Fantasy Consoles, 64KB ROMs, Wasmi Handhelds & Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
- [Uxn / Varvara 16-Bit Virtual Machine & ROM Ecosystem (2026)](./uxn-varvara-16bit-virtual-machine-and-rom-ecosystem-2026.md)
- [Libretro Run-Ahead & Serialization Quirk Flags for ROC Arcade ABI](./libretro-run-ahead-and-serialization-quirk-flags-for-roc-arcade-abi.md)
- [roc-ray 0.1.2, Roc 0.1.0 Zig Host, Headless Scripting & Resource Budgets for ROC Arcade (2026)](./roc-ray-012-roc-010-zig-host-headless-scripting-and-resource-budgets-for-roc-arcade-2026.md)
