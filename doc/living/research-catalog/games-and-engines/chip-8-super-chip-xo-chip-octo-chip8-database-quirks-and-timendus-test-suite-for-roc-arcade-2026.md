# CHIP-8, Super-CHIP, XO-CHIP, Octo, `chip-8-database` Quirk Schemas & `Timendus/chip8-test-suite`: Minimal VM & Conformance Lessons for ROC Arcade

- **Category**: Games & Engines (Lane 1)
- **Last Researched**: 2026-12-25
- **Next Refresh**: 2027-06-25
- **Tracking**: Refs #20785, Refs #28437
- **Relevance**: High — ROC Arcade Catalog (`#28437`), deterministic cartridge ABI versioning, hash-addressed quirk auto-configuration, self-contained visual conformance ROM suites, and tiny-VM audio/framebuffer budgets

## 1. Executive Summary

Created in 1977 by Joseph Weisbecker as a 512-byte interpreted virtual machine for the RCA COSMAC VIP, **CHIP-8** is the historical ancestor of modern fantasy consoles (`PICO-8`, `TIC-80`, `WASM-4`, `Uxn/Varvara`) and remains one of the cleanest real-world case studies in **spec drift, quirk taxonomy, and conformance testing** ([CHIP-8 Database](https://github.com/chip-8/chip-8-database); [FredyGames — Fantasy Consoles Explained (Oct 2026)](https://fredygames.com/guides/fantasy-consoles-explained/)).

Over nearly five decades, CHIP-8 split into three primary tiers — **original COSMAC VIP CHIP-8** (`64x32`, 4 KB), **HP48 Super-CHIP / SCHIP** (`128x64`, scrolling, persistent flag registers), and **John Earnest's MIT-licensed `XO-CHIP` + `Octo` IDE** (64 KB address space, 2-bitplane 4-color `128x64` display, 16-byte programmable audio pattern buffer, PNG source cartridges, and single-file HTML export) ([GitHub — `JohnEarnest/Octo`](https://github.com/JohnEarnest/Octo); [XO-CHIP Specification](https://github.com/JohnEarnest/Octo/blob/gh-pages/docs/XO-ChipSpecification.md)). Because historical interpreters disagreed on subtle opcode semantics, the community solved compatibility through two reusable engineering artifacts that map directly onto **ROC Arcade (`#28437`)**:

1. **`chip-8/chip-8-database`**: A 4-file JSON Schema catalog (`sha1-hashes.json`, `programs.json`, `platforms.json`, `quirks.json`) that lets any host hash a cartridge binary at load time and auto-configure platform tier, tick rate, key mappings, palette, and exact quirk flags without prompting the player ([GitHub — `chip-8/chip-8-database`](https://github.com/chip-8/chip-8-database); [CHIP-8 Database Docs](https://chip-8.github.io/database/)).
2. **`Timendus/chip8-test-suite`**: A suite of self-contained ROMs (`Corax+`, `Flags`, `Quirks`, `Keypad`, `Beep`, `Scrolling`) that visually and deterministically verify opcode edge cases, register-flag ordering, VBlank pacing, and all six classic quirk axes across low-res and high-res modes ([GitHub — `Timendus/chip8-test-suite`](https://github.com/Timendus/chip8-test-suite/blob/main/README.md)).

## 2. Architecture & Tier Evolution (`CHIP-8` → `SCHIP` → `XO-CHIP`)

| Tier                            | Memory                             | Display                              | Audio                                                 | Call Stack                             | Key Extensions / Constraints                                                                                                                   |
| :------------------------------ | :--------------------------------- | :----------------------------------- | :---------------------------------------------------- | :------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------- |
| **COSMAC VIP CHIP-8 (1977)**    | 4 KB (first 512 B reserved)        | `64x32`, 1-bit (2 colors)            | 60 Hz single buzzer                                   | 12 levels                              | 16 × 8-bit `v0`–`vF` registers, 16-key hex pad, XOR sprite blit (`Dxyn`)                                                                       |
| **Super-CHIP (HP48, 1990s)**    | 4 KB                               | `128x64` hires + `64x32` lores       | 60 Hz buzzer                                          | 16 levels                              | `16x16` sprites (`Dxy0`), scroll down/left/right, 8 persistent RPL flag registers; introduced shift/memory/jump quirks                         |
| **XO-CHIP (`Octo`, 2014–2026)** | **64 KB** (full 16-bit `pc` & `i`) | `128x64`, **2 bitplanes (4 colors)** | **16-byte (128-bit) pattern buffer** + pitch register | 16 levels (halt on overflow/underflow) | Double-wide `0xF000 NNNN`, range load/save (`5XY2`/`5XY3`), `plane n` (`FN01`), `audio` (`F002`), `pitch := vx` (`FX3A`), `scroll-up` (`00DN`) |

### 2.1 XO-CHIP Instruction Design & Discipline

Per [`XO-ChipSpecification.md`](https://github.com/JohnEarnest/Octo/blob/gh-pages/docs/XO-ChipSpecification.md) and [Octo Issue #56](https://github.com/JohnEarnest/Octo/issues/56), XO-CHIP deliberately avoids instruction-set bloat while fixing CHIP-8's four hardest bottlenecks:

- **16-bit addressing (`0xF000 0xNNNN`)**: Loads a full 16-bit address into `i` (requiring compliant interpreters to avoid masking `pc` or `i` to 12 bits). Crucially, conditional skip instructions (`3xnn`, `4xnn`, `5xy0`, `9xy0`, `Ex9E`, `ExA1`) must skip **4 bytes** instead of 2 when skipping a double-wide `0xF000 NNNN` instruction — an intentional feature-detection idiom on older interpreters.
- **Range register transfers (`0x5XY2` / `0x5XY3`)**: Adopted from VIPER-era CHIP-8E, saving/loading an inclusive register slice `vx - vy` without mutating `i`, cleanly eliminating `Fx55`/`Fx65` memory-increment ambiguity.
- **2-bitplane 4-color graphics (`0xFN01`, `0 <= n <= 3`)**: Selects plane 1, plane 2, both, or neither by bitmask; overlapping set pixels produce a fourth color, preserving full backward compatibility with 1-plane CHIP-8/SCHIP drawing.
- **Programmable 1-bit wavetable audio (`0xF002` + `0xFX3A`)**: Loads 16 bytes (128 1-bit samples) into a looping pattern buffer played at `4000 * 2^((vx - 64)/48)` Hz (e.g., `vx = 247` → `56200.06 Hz`). The playback phase resets **only** when the sound timer reaches or is set to `0` — not when `buzzer := vx` reloads a nonzero timer — enabling seamless continuous waveforms across frames.
- **Strict call-stack bounds**: Compliant XO-CHIP hosts halt with an error on call-stack overflow (>16) or empty return rather than silently corrupting memory.

### 2.2 `Octo` Tooling & Cartridge Distribution

[`JohnEarnest/Octo`](https://github.com/JohnEarnest/Octo) (MIT) pairs a browser-based high-level assembler/debugger with:

- **Source-embedded PNG cartridges**: Shareable image files carrying program source so players can inspect and remix cartridges directly.
- **Single-file HTML export ([`standalone.html`](https://github.com/JohnEarnest/Octo/blob/gh-pages/standalone.html))**: Bundles the JS runtime, tick-rate loop, VBlank draw guard (`vBlankQuirks` halting frame execution on `0xD0`), and Web Audio pattern synth into a zero-dependency web page.
- **Native CLI (`c-octo`) & experimental standalone binaries (`Doct`)**: Enables headless CI assembly/testing alongside browser authoring (note minor CLI/web edge-case parity issues like trailing-zero trimming tracked in [Octo Issue #181](https://github.com/JohnEarnest/Octo/issues/181)).

## 3. Quirk Taxonomy & Conformance Testing

### 3.1 The Six Classic Quirk Axes (`Timendus/chip8-test-suite`)

[`Timendus/chip8-test-suite`](https://github.com/Timendus/chip8-test-suite/blob/main/README.md) isolates the exact six behavioral divergences that break real-world ROMs across CHIP-8, Super-CHIP (legacy vs. modern), and XO-CHIP, reporting per-mode values (`NONE`, `HRES`, `LRES`, `BOTH`) and diagnostic codes (`ERR1`, `ERR2`, `SLOW`):

1. **`vF reset`**: Logical ops (`8xy1` OR, `8xy2` AND, `8xy3` XOR) reset `vF = 0` on COSMAC VIP, whereas SCHIP/XO-CHIP leave `vF` untouched.
2. **`Memory`**: `Fx55`/`Fx65` increment `i` on COSMAC VIP and XO-CHIP, whereas SCHIP leaves `i` unchanged.
3. **`Display wait`**: `Dxyn` waits for VBlank (capping draws at 60 sprites/sec) on VIP; crucially, the wait occurs **before** drawing so instructions after `Dxyn` still run in the same frame — halting after draw triggers `SLOW` ([Dhiva-Labs/chip8](https://github.com/Dhiva-Labs/chip8)).
4. **`Clipping`**: Sprites past screen edges clip (VIP/SCHIP) vs. wrap around (XO-CHIP), while initial origin coordinates always wrap modulo display width/height.
5. **`Shifting`**: `8xy6`/`8xyE` shift `vY` into `vX` (VIP/XO-CHIP) vs. shifting `vX` in place (SCHIP).
6. **`Jumping`**: `Bnnn` jumps to `nnn + v0` (VIP/XO-CHIP) vs. `nnn + vX` where `X` is the high nibble of `nnn` (SCHIP).

Beyond quirks, the **Flags test** checks that arithmetic opcodes write the result register _before_ writing `vF` (so `vF` holds the carry/borrow flag when `X == F`), and the **Keypad test** validates that `Fx0A` blocks until **key release** rather than key press. Passing `0x1FF = 1/2/3` lets headless CI harnesses bypass the interactive menu and assert framebuffer hashes automatically ([Dhiva-Labs/chip8](https://github.com/Dhiva-Labs/chip8)).

### 3.2 Hash-Addressed Catalog Auto-Configuration (`chip-8-database`)

[`chip-8/chip-8-database`](https://github.com/chip-8/chip-8-database) ([docs](https://chip-8.github.io/database/)) eliminates manual emulator configuration via a 5-step lookup pipeline:

1. Hash the loaded ROM binary (`SHA-1` in `chip-8-database`; **BLAKE3** for ROC Arcade).
2. Map hash → program index (`sha1-hashes.json`).
3. Read program & ROM metadata (`programs.json`: title, authors, release date, event/jam, key bindings, palette overrides, `tickrate`).
4. Resolve minimal supported platform (`platforms.json`: resolution, default tick rate, default quirks).
5. Apply per-ROM quirk overrides (`quirks.json`) before boot.

## 4. Failure Modes & Cross-Platform / Wasm Implications

- **Unbounded hot-loop timing**: Classic CHIP-8 programs poll the 60 Hz delay timer in tight loops (`loop vx := delay if vx != 0 then again`), wasting host CPU/battery on mobile and Wasm unless the runtime caps instructions per frame (`tickrate`) or recognizes the wait idiom ([Octo Issue #56](https://github.com/JohnEarnest/Octo/issues/56)).
- **Audio buffer phase clicks**: Resetting the 128-bit pattern cursor on every `buzzer := vx` refresh produces audible 60 Hz clicking; Web Audio (`AudioWorklet`) and Android Oboe backends must preserve phase across timer reloads until `st == 0`.
- **Silent compatibility drift**: Without an explicit platform/quirk manifest baked into the cartridge header or hash database, future host bug fixes silently break older cartridges that depended on legacy behavior.

## 5. Concrete Relevance to ROC Arcade (`#28437`) & `id`

1. **Hash-addressed cartridge capability & quirk catalog**: Adopt the `chip-8-database` 4-schema pattern (`hashes` → `programs` → `platforms` → `quirks`), upgraded to **BLAKE3** hashes, inside `doc/roc-arcade-program/` so the ROC Arcade host can auto-configure ABI tier, tick rate, key bindings, and legacy quirk flags for every catalog cartridge with zero user prompts.
2. **Self-contained ROC Arcade Conformance Cartridge Suite**: Mirror `Timendus/chip8-test-suite` by shipping a small set of deterministic ROC Arcade conformance cartridges (ABI opcodes, fixed-point flags, VBlank/input-release timing, audio phase continuity, clipping/wrapping) with a non-interactive test-selector register (like `0x1FF`) so headless CI can validate Rust/Wasm/Android hosts on every PR.
3. **1-bit wavetable & 2-plane sprite budget inspiration**: XO-CHIP's 16-byte pattern buffer (`F002`/`FX3A`) and 2-plane 4-color `128x64` mode show how far ultra-tiny, deterministic media primitives stretch for jam cartridges (Octojam) and sub-100 KB `id` browser/Wasm embeds.

## 6. Related Research Catalog Articles

- [Uxn / Varvara 16-Bit Virtual Machine & ROM Ecosystem (2026)](./uxn-varvara-16bit-virtual-machine-and-rom-ecosystem-2026.md)
- [WASM-4 & Firefly Zero (2025–2026): WebAssembly Fantasy Consoles, 64 KB ROMs & Built-In Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
- [PICO-8 `0.2.6`–`0.2.7`: z8lua Preprocessor Removal, Untrusted Cart Security Patch & Splore Prefetch (2026)](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md)
- [TIC-80 `1.4.1`: WebGPU Player, Sokol Wasm, PCM Channel & Zig `0.17` (2026)](./tic-80-141-webgpu-player-sokol-wasm-pcm-channel-and-zig-017-2026.md)
- [Vircon32 32-Bit Virtual Console, Embedded BIOS & Libretro Savestate Trade-Offs (2026)](./vircon32-32bit-virtual-console-embedded-bios-libretro-v17-savestate-tradeoffs-and-roc-arcade-2026.md)
- [Libretro Run-Ahead & Serialization Quirk Flags for ROC Arcade ABI](./libretro-run-ahead-and-serialization-quirk-flags-for-roc-arcade-abi.md)

## 7. Primary Sources

- [GitHub — `JohnEarnest/Octo`](https://github.com/JohnEarnest/Octo) & [XO-CHIP Specification (`XO-ChipSpecification.md`)](https://github.com/JohnEarnest/Octo/blob/gh-pages/docs/XO-ChipSpecification.md)
- [GitHub — `JohnEarnest/Octo` `standalone.html`](https://github.com/JohnEarnest/Octo/blob/gh-pages/standalone.html), [Issue #56 (XO-CHIP Instruction Discipline)](https://github.com/JohnEarnest/Octo/issues/56), & [Issue #181 (CLI vs. Web Parity)](https://github.com/JohnEarnest/Octo/issues/181)
- [GitHub — `chip-8/chip-8-database`](https://github.com/chip-8/chip-8-database), [CHIP-8 Database Docs](https://chip-8.github.io/database/), & [CHIP-8 Extensions and Compatibility](https://chip-8.github.io/extensions/)
- [GitHub — `Timendus/chip8-test-suite`](https://github.com/Timendus/chip8-test-suite/blob/main/README.md)
- [GitHub — `Dhiva-Labs/chip8` (Headless `0x1FF` Test-Suite Validation)](https://github.com/Dhiva-Labs/chip8)
- [FredyGames (Oct 11, 2026) — Fantasy Consoles Explained: CHIP-8, TIC-80 and WASM-4](https://fredygames.com/guides/fantasy-consoles-explained/)
