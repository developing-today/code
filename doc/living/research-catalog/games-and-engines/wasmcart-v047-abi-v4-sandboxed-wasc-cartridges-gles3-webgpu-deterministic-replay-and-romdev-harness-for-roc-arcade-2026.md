# `wasmcart` (`v0.47.3`, ABI v4): Sandboxed `.wasc` WebAssembly Cartridges, GLES3/WebGPU Dual-Tier ABI, Deterministic Replay, & `romdev` Harness for ROC Arcade (2026)

- **Lane**: `research-library-lane1` (Games & Engines)
- **Batch**: `research-library-lane1-b140-v1`
- **Date**: 2026-12-28
- **Status**: Living Research Reference
- **Related Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

While earlier WebAssembly fantasy consoles such as **WASM-4** (`64 KB` linear memory, `160x160` 4-color framebuffer) and **Firefly Zero** deliberately impose 8-bit/16-bit hardware ceilings, **`wasmcart`** ([wasmcart.org](https://wasmcart.org/), [`wasmcart/wasmcart`](https://github.com/wasmcart/wasmcart), reaching **`v0.47.3`** and **ABI v4** in December 2026) demonstrates a fundamentally different cartridge model directly aligned with the **ROC Arcade Program (`#28437`)**: an open, capability-sandboxed **`.wasc`** WebAssembly cartridge standard with **no artificial memory or resolution limits**, hardware **OpenGL ES 3.0 / WebGL2** on every host, an optional **WebGPU** tier, float audio, real threads, deterministic replay, and a single portable artifact that runs unchanged across browsers, desktops, Android, RetroArch, retro handhelds, and terminal renderers.

Equally significant for `developing-today/code` (`Roc`, `id`, `Launchpad`, and ROC Arcade CI) is the surrounding late-2026 tooling ecosystem:

- **Tiny 3-Export ABI (`wc_get_info`, `wc_init`, `wc_render`)**: Any language that compiles to standalone Wasm (C/C++/Zig via `raylib 6.2` or `cartwheel`, Rust via `Macroquad` or `Bevy` WebGPU, plus SDL2 via [`wasmcart-sdl2`](https://github.com/wasmcart/wasmcart-sdl2)) can target the contract directly; alternatively, developers can skip Wasm compilation entirely by bundling Lua, Python, Ruby, GDScript, JavaScript, or a **Defold** project (`wasmcart-defold`) inside a `.wasc` cartridge alongside a prebuilt Wasm engine runtime ([wasmcart.org](https://wasmcart.org/), [GitHub `wasmcart` topic](https://github.com/topics/wasmcart)).
- **Deterministic Replay + Structurally-Absent Opt-In Debug ABI + `romdev` (`0.176.0`) Harness**: Cartridges guarantee byte-identical deterministic replay for a given seed and can expose an opt-in debug ABI that is structurally absent in release builds when unused. Paired with [`monteslu/romdev`](https://github.com/monteslu/romdev/blob/main/packages/romdevtools/CHANGELOG.md) (`0.176.0`, Dec 21, 2026), automated agents and CI gates can step frames, schedule `looks[]` screenshot crops + memory reads + debug commands in a single request, and test unpacked cartridge directories live without repacking.

## 2. Architecture & ABI v4 Contract

### 2.1 Capability-Sandboxed Cartridge Model

A `wasmcart` cartridge is a standalone WebAssembly module (packaged as a single `.wasc` archive containing code and assets, with `manifest.json` optional — if absent, entry defaults to `cart.wasm` and all other fields take defaults, and hosts MUST NOT refuse a manifest-free cart) ([GitHub `wasmcart/wasmcart`](https://github.com/wasmcart/wasmcart)).

- **Zero Ambient Authority**: Cartridges have **no filesystem, no syscalls, and no ambient authority**. They own their linear memory and interact with the host solely through a narrow ABI: the host writes input and timing, calls `wc_render()` once per frame (~60 fps), and reads back pixels and audio.
- **Opt-In Capabilities**: Minimal carts take ~40 lines of C. Networking (explicit host allowlists), pointer/keyboard input, and debug fields are strictly opt-in via struct flags.
- **Three Exported Functions & Shared Structs**:
  - `wc_get_info() -> wc_info_t*`: Returns a pointer to `wc_info_t` describing `version = WC_ABI_VERSION` (`4` as of Dec 2026; hosts refuse carts below their supported ABI), framebuffer/render target dimensions, audio ring, input pads, save data, and timing ([C/C++ on wasmcart](https://wasmcart.org/languages/c)).
  - `wc_init()`: Called once at startup after resolution negotiation.
  - `wc_render()`: Called every frame (~60 fps).
- **Input & Headers**: The spec repository's `include/` ships reusable C headers (`wasmcart.h`, `wc_cart.h`, `wc_fb.h`, `wc_gl.h`, `wc_gl_blit.h`, `wc_math.h`, `wc_mat4.h`, `wc_vec3.h`, `wc_pcm_mixer.h`). Up to **4 gamepads** are supported natively, with each `wc_pad_t` occupying **20 bytes** (`uint32_t` button mask + `int16` sticks + `int16` triggers from `0` to `WC_TRIGGER_MAX = 32767`). Hosts map keyboards onto pads and can draw touchscreen overlays strictly for the buttons declared by the cart.

### 2.2 Graphics Tiers, Resolution Negotiation, & Zero-Copy DMA Blit

`wasmcart` cleanly separates **cart rendering budget** from **host display scaling**:

1. **Two-Step Resolution Negotiation**: Before `wc_init()`, the host writes `wc_host_info_t.preferred_width` / `preferred_height` (`0` = no preference). The cart chooses its actual rendering resolution and writes `wc_info_t.width` / `height`. Display scaling, letterboxing, fullscreen, and window resize remain strictly the host's job (the bundled player opens carts `<= 400px` tall at `2x` for legibility while rendering at native cart resolution).
2. **Dynamic Mid-Game Resolution Changes**: Both software, GL, and WebGPU carts may resize dynamically during play by resizing their render target (or calling `wgpuSurfaceConfigure` for WebGPU) and updating `wc_info_t.width` / `height`; conforming hosts read dimensions after each `wc_render()` ([GitHub `wasmcart/wasmcart`](https://github.com/wasmcart/wasmcart), [`romdev` `CHANGELOG.md`](https://github.com/monteslu/romdev/blob/main/packages/romdevtools/CHANGELOG.md)).
3. **GLES3/WebGL2 Baseline (`gpu_api = 1`) vs. Optional WebGPU Tier**:
   - Rendering mode is declared once in `wc_get_info()` and cannot switch modes mid-run (no hybrid CPU+GL compositing; 2D HUDs over 3D scenes render through the chosen GPU API).
   - **Compile-Time GL Imports**: Because WebAssembly has no `eglGetProcAddress`, every GL function must be statically declared as a Wasm import at compile time ([C/C++ on wasmcart](https://wasmcart.org/languages/c)).
   - **Recommended GL DMA Blit Even for 2D Pixel Buffers**: Even pure 2D pixel-buffer carts are recommended to set `gpu_api = 1` and upload pixels via `glTexImage2D` (DMA transfer without CPU waiting/conversion). Project benchmarks report 1080p 2D games jumping from **30 fps** (CPU pixel copy) to **60 fps** with GL blit ([GitHub `wasmcart/wasmcart`](https://github.com/wasmcart/wasmcart)).
   - **Dual-Import Fallback**: Hosts reject unsupported `gpu_api` values (e.g., WebGPU-only carts on GL-only hosts), while a cart that imports both GL and WebGPU runs everywhere and queries the host to see which backend it received ([`SPEC.md`](https://github.com/wasmcart/wasmcart/blob/main/SPEC.md)).

## 3. Ecosystem Comparison: `wasmcart` vs. WASM-4, Firefly Zero, & Picotron

| Dimension               | `wasmcart` (`v0.47.3`, ABI v4)                                                                     | WASM-4                           | Firefly Zero                        | Picotron (`v0.3.0`)                   |
| ----------------------- | -------------------------------------------------------------------------------------------------- | -------------------------------- | ----------------------------------- | ------------------------------------- |
| Primary Goal            | Unconstrained portable Wasm game cartridge ABI                                                     | Minimal 8-bit fantasy console    | Handheld-first Wasm fantasy console | 16-bit fantasy workstation OS         |
| Memory / Size Ceiling   | None (scales from 2 KB Snake to 3D shooters)                                                       | 64 KB linear memory              | Handheld RAM budget (`wasmi`)       | 256 KB `.p64.png` / RAM-bound `.p64`  |
| Graphics Pipeline       | Mandatory GLES3/WebGL2 + optional WebGPU + SW FB                                                   | 160x160 4-color MMIO framebuffer | 240x160 software 2D                 | 480x270 64-color software + `tline3d` |
| Audio                   | Float PCM audio + `wc_pcm_mixer.h`                                                                 | 4-channel chiptune synth         | Embedded synth/PCM                  | `PFX6416` 64-node 16-ch synth         |
| Language / Engine Story | Any Wasm compiler (C/C++/Zig/Rust) + prebuilt Defold/Lua/Python/Ruby/GDScript/JS carts             | Any Wasm compiler (no-std/tiny)  | Rust/Go/Zig/C -> Wasm               | Modified Lua 5.4 (8M inst/sec)        |
| Determinism & Debug CI  | Seed-deterministic replay + opt-in debug ABI + `romdev` `looks[]` harness                          | 64 KB snapshot rollback (GGPO)   | Built-in rollback netplay           | POD saves + headless CLI              |
| Host Reach              | Browser, Desktop (`wasmcart-native`/libnode), Android, RetroArch, handhelds, terminal (`retroemu`) | Browser, native, libretro        | Custom ESP32/RP2040 handheld + emu  | Win/Mac/Linux/Raspi/Web               |

## 4. `romdev` (`0.176.0`) & `retroemu`: AI-Ready Deterministic Cartridge Verification

A standout lesson for **ROC Arcade (`#28437`)** is how [`monteslu/romdev`](https://github.com/monteslu/romdev/blob/main/packages/romdevtools/CHANGELOG.md) and [`monteslu/retroemu`](https://github.com/monteslu/retroemu) operationalize cartridge testing and headless inspection:

- **Single-Request Scheduled `looks[]` Verification (`romdev` `0.160.0`+)**: `frame({op:'step'})`, `input({op:'sequence'})`, and `input({op:'policy'})` accept a `looks: [{frame, shot?, fields?, commands?, maxFrames?}]` schedule. At each target frame, the host captures a PNG screenshot (full or `{path, crop}`), reads exported debug fields, and executes debug commands sequentially (with each cart reply describing the exact frame shown in the shot). A verification gate that previously required dozens of sequential RPC round trips executes in **one deterministic batch call**.
- **Unpacked Cart Directory Hot-Loop (`0.156.3`)**: `loadMedia` loads unpacked cart directories identically to packed `.wasc` archives (resolving `assets/...` prefixes transparently), eliminating archive-repack friction during scripted or agent-assisted iteration.
- **Universal Terminal Fallback (`retroemu`)**: Renders any `.wasc` cartridge in any terminal using foreground-color ASCII on black (`--symbols ascii --fg-only`), avoiding broken Unicode block/sextant/braille glyph rendering across fonts.

## 5. Failure Modes, Caveats, & Engineering Trade-Offs

1. **ABI Churn Prior to `1.0`**: `wasmcart` is at **`v0.47.3`** (ABI v4, with additive extensions like `"Asset prefetch"` landing in [`wasmcart-native`](https://github.com/wasmcart/wasmcart-native) in Dec 2026). Hosts strictly refuse carts below their ABI floor, so pinning an exact ABI version and shipping a compatibility test suite is mandatory before treating `.wasc` as an archival format.
2. **Static GL Import Friction**: Because Wasm lacks `eglGetProcAddress`, C/C++/Rust engines that dynamically load OpenGL function pointers require a compile-time shim (such as `wasmcart-sdl2` or explicit Wasm imports) before targeting `gpu_api = 1`.
3. **Browser Module Resolution Quirk**: The JS reference host (`wasmcart/web`) imports `fflate` by bare specifier, requiring a bundler or browser `<script type="importmap">` in zero-build web hosts ([GitHub `wasmcart/wasmcart`](https://github.com/wasmcart/wasmcart)).
4. **WebGPU Fragmentation vs. GLES3 Universality**: Bevy WebGPU carts require a WebGPU-capable host; targeting GLES3/WebGL2 (or dual-importing both GL and WebGPU) remains necessary for universal reach across older Android devices, retro handhelds, and RetroArch cores.
5. **Native Host Weight (`wasmcart-native`)**: The reference native host layers on `libnode`, which simplifies JS/Wasm parity but carries higher binary/memory overhead than a pure Rust (`wasmtime`/`wasmi` + `wgpu`) host appropriate for `id` and `Roc`.

## 6. Concrete Relevance & Recommendations for ROC Arcade (`#28437`), `id`, & `Launchpad`

1. **Adopt `wasmcart`'s 3-Export + Capability-Flag ABI Pattern for ROC Arcade Host Design**: ROC Arcade's pure-functional Roc games can compile cleanly to a `wc_get_info` / `wc_init` / `wc_render`-style zero-ambient-authority boundary where host-provided input (`20`-byte `wc_pad_t`), deterministic seed, and resolution negotiation (`wc_host_info_t -> wc_info_t`) keep cartridges 100% portable across browser, Android, desktop, and Nix-packaged cabinet hosts.
2. **Standardize on GPU DMA Blit (`gpu_api = 1` / `wgpu` Texture Upload) Even for 2D Pixel Carts**: Avoid CPU-side per-frame pixel format conversion at 1080p+; mirror `wasmcart`'s finding (30 fps -> 60 fps) by presenting 2D Roc Arcade framebuffers through a thin GPU texture upload pass.
3. **Adopt `romdev`'s Single-Request `looks[]` Deterministic CI Gate**: Integrate a `looks[]`-style batch frame-step + cropped screenshot + opt-in debug-field assertion contract into `doc/roc-arcade-program/` so automated agents and CI pipelines can verify gameplay regressions in a single deterministic run while stripping debug hooks completely from release `.wasc`/Roc cartridges.
4. **Evaluate `.wasc` Packaging for `id` & `Launchpad` Distribution**: Manifest-optional single-file `.wasc` archives (paired with unpacked-directory dev loading) map cleanly onto content-addressed `id` blobs and Cloudflare edge/PWA delivery without per-platform cross-compilation.

## 7. Related Catalog Entries

- [WASM-4 & Firefly Zero (2025–2026): WebAssembly Fantasy Consoles, 64 KB ROMs, `wasmi` Handhelds, & Built-In Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
- [WASM-4 64 KB Linear Memory Snapshot Pattern for ROC Arcade](./wasm4-64kb-linear-memory-snapshot-pattern-for-roc-arcade.md)
- [Wasm-First PWA Cartridge Delivery from `repsiman` for ROC Arcade (Starter)](./wasm-first-pwa-cartridge-delivery-from-repsiman-for-roc-arcade-starter.md)
- [Defold `1.13` to `1.14` & LÖVE `12` Late-2026 Refresh](./defold-113-to-114-and-love-12-late-2026-refresh.md)
- [`wgpu` & `naga` (2025–2026): Pure-Rust WebGPU/Vulkan/Metal/DX12, MSRV 1.87, & WGSL/SPIR-V Translation](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)
- [Picotron `0.3.0`: Fantasy Workstation, `PFX6416`, `POD`, & `8 MIPS` Contract (2026)](./picotron-030-fantasy-workstation-pfx6416-pod-and-8mips-contract-2026.md)

## 8. Primary Sources

- [`wasmcart` Official Site (ABI overview, languages, engines, & hosts)](https://wasmcart.org/)
- [GitHub — `wasmcart/wasmcart` (Spec + JS reference hosts)](https://github.com/wasmcart/wasmcart)
- [GitHub — `wasmcart/wasmcart` `SPEC.md` (Dec 10, 2026)](https://github.com/wasmcart/wasmcart/blob/main/SPEC.md)
- [`wasmcart` — C and C++ Reference Path (`wc_get_info`, `wc_info_t`, `wc_pad_t`, headers)](https://wasmcart.org/languages/c)
- [GitHub — `wasmcart/wasmcart-sdl2` (SDL2 backend & porting toolkit)](https://github.com/wasmcart/wasmcart-sdl2)
- [GitHub — `wasmcart/wasmcart-native` (Native `libnode` host & ABI v4 Asset Prefetch)](https://github.com/wasmcart/wasmcart-native)
- [GitHub Topic — `wasmcart` (`wasmcart-defold`)](https://github.com/topics/wasmcart)
- [GitHub — `monteslu/retroemu` (Retro & `wasmcart` terminal/browser runtime)](https://github.com/monteslu/retroemu)
- [GitHub — `monteslu/romdev` `packages/romdevtools/CHANGELOG.md` (`0.156`–`0.176.0`, Dec 21, 2026)](https://github.com/monteslu/romdev/blob/main/packages/romdevtools/CHANGELOG.md)
