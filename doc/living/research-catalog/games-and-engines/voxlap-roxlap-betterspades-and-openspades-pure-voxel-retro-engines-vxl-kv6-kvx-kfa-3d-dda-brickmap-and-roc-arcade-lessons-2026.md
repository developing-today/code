# Voxlap, `roxlap`, `BetterSpades`, & `OpenSpades`: Pure-Voxel Retro Engine Architectures (`.vxl`/`.kv6`/`.kvx`/`.kfa`), 3D-DDA Brickmaps, Clean-Room Rust Reimplementation, & ROC Arcade Lessons

- **Lane**: Research Library Lane 1 — Games & Engines (`#20785`, `#28437`)
- **Primary Upstreams**: [`Ericson2314/voxlap`](https://github.com/Ericson2314/voxlap) (portable C++/SDL port of Ken Silverman's Voxlap), [`NCrashed/roxlap`](https://github.com/NCrashed/roxlap) (clean-room Rust reimplementation), [`vuolen/slab6-mirror`](https://github.com/vuolen/slab6-mirror) (SLAB6 editor mirror), [`xtreme8000/BetterSpades`](https://github.com/xtreme8000/BetterSpades) (`v0.1.5`, GL/ES 1.1 + `libvxl`), & [`yvt/openspades`](https://github.com/yvt/openspades/releases) (`0.1.3`)
- **Status**: Living research note (producer-complete, statically audited).

---

## 1. Executive Summary

Ken Silverman's **Voxlap** engine—which powered cult classics _Voxelstein 3D_, _Ace of Spades_, and tools like `Slab6` and `Voxed`—demonstrated how destructible, volumetric 3D worlds and animated voxel sprites could run at interactive frame rates **entirely on the CPU with zero GPU shaders**. Its architecture remains remarkably instructive for **ROC Arcade (`#28437`)** software renderers, deterministic multiplayer physics, and Wasm/low-end targets:

1. **Classic Voxlap (`VOXLAP5.C` + MASM `V5.ASM`)**: Uses a column-coherent software raycaster with scanline fill, distance-based MIP thresholds (`vxlmip=192`, `kv6mip=128`), configurable raycast column width (`anginc=1..8`), and per-face cube shading offsets (`faceshade`). Historically tied to 32-bit Windows, MASM assembly, `/J` unsigned-char defaults, and `/TP` C-as-C++ compilation.
2. **Clean-Room Rust (`NCrashed/roxlap`)**: Replaces Voxlap's global-state C/ASM internals with a portable, clean-room **per-pixel 3D-DDA over a brickmap** (zero Voxlap C source), while remaining **format-compatible** with `.vxl` (worlds), `.kv6`/`.kvx` (voxel sprites), and `.kfa` (limb/bone animation rigs). Replaces global `vx5.colfunc` callbacks with Rust closure-based color callbacks for procedural/jittered/textured real-time voxel editing.
3. **Open-Source _Ace of Spades_ Ecosystem (`BetterSpades` & `OpenSpades`)**: Shows two distinct modernization paths—ultra-portable C/OpenGL 1.1+ES (`BetterSpades` `v0.1.5`, MIT `libvxl` + `enet` + `libdeflate`, runs even on embedded hardware like Steam Link) versus modern shader-enhanced rendering (`OpenSpades` `0.1.3`, HDR linear pipeline + software renderer fallback).

---

## 2. Format & Engine Architecture Matrix

| Engine / Tool                                                                         | Language & Renderer                                            | On-Disk Formats                                                            | Key Architectural Characteristics                                                                                                                           |
| :------------------------------------------------------------------------------------ | :------------------------------------------------------------- | :------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Voxlap** (original / [`Ericson2314/voxlap`](https://github.com/Ericson2314/voxlap)) | C-as-C++ + MASM `V5.ASM`; CPU column raycast + scanline fill   | `.vxl`, `.sxl`, `.kv6`, `.kfa`, `.wav`, `.png`                             | Global `vx5.colfunc` state; non-default `/J` unsigned char + `/TP` C++ compile flags; DirectDraw/DirectInput originally, SDL port removes Windows-only deps |
| **[`NCrashed/roxlap`](https://github.com/NCrashed/roxlap)**                           | Pure Rust (clean-room); CPU per-pixel **3D-DDA over brickmap** | `.vxl`, `.kv6`, `.kvx`, `.kfa`                                             | Zero Voxlap C source; closure-based color callbacks replacing global `vx5.colfunc`; independent lighting, voxel editing, bone solving, and projection       |
| **[`BetterSpades`](https://github.com/xtreme8000/BetterSpades)** (`v0.1.5`)           | C; OpenGL 1.1 / OpenGL ES 1.1                                  | `.vxl` via MIT `libvxl`                                                    | Targets low-end & embedded rigs (e.g., Steam Link); deps include `GLFW3`, `OpenAL soft`, `libdeflate`, `enet`, `microui`, `LodePNG`                         |
| **[`OpenSpades`](https://github.com/yvt/openspades/releases)** (`0.1.3`)              | C++; OpenGL (linear HDR) + software fallback                   | `.vxl` / `.kv6` (AoS 0.75/0.76β compat)                                    | Replays classic _Ace of Spades_ physics/recoil; adds `cg_smp`, PNG/JPEG screenshots, and configurable HUD/localization                                      |
| **[`Slab6`](https://github.com/vuolen/slab6-mirror)**                                 | Classic editor                                                 | `.kvx` (Build engine: _Shadow Warrior_, _Blood_), `.kv6` (Voxlap/Evaldraw) | Shared voxel-sprite lineage connecting Ken Silverman's Build Engine and Voxlap eras                                                                         |

---

## 3. Technical Deep Dive: Classic Voxlap vs. `roxlap` Brickmap 3D-DDA

### 3.1 Column-Coherent Raycasting & Runtime Knobs in Voxlap

From [`Ericson2314/voxlap`](https://github.com/Ericson2314/voxlap):

- **Software Scalability Knobs**: Rather than changing mesh LOD pipelines, Voxlap exposes clean runtime levers for weak CPUs:
  - `/anginc=#` (`1..8`): adjusts raycast column width (direct resolution/detail vs. frame rate trade-off).
  - `/scandist=#`: caps maximum world-raycast radius.
  - `/vxlmip=#` (default `192`) and `/kv6mip=#` (default `128`): control distance MIP-mapping transitions for terrain and sprites.
  - `/lightmode=0|1|2`: switches between unlit, face-shaded directional lighting (`/faceshade=#,#,#,#,#,#`), and dynamic point lights.
- **Asset & Build Friction**: Original Voxlap requires compiling `.c` files as C++ (`/TP`), forcing `char` unsigned (`/J`), assembling 32-bit x86 `V5.ASM` via MASM, and statically linking legacy Windows DirectX libraries. Even early Rust FFI demos ([`bbodi/rust-voxlap-test`](https://github.com/bbodi/rust-voxlap-test)) required 32-bit Windows Rust nightly and precompiled Visual Studio 2010 `voxlap.lib`/`voxlap.dll` artifacts—demonstrating why legacy non-portable C/ASM engines rot quickly outside emulation.

### 3.2 Why `roxlap` Uses a Brickmap 3D-DDA Instead

- Rather than cloning Voxlap's x86-tuned column-coherent assembly renderer, [`NCrashed/roxlap`](https://github.com/NCrashed/roxlap) adopts a **per-pixel 3D-DDA traversal over a brickmap**.
- **Design Trade-Offs**:
  - _Pros_: Clean-room licensing (no Voxlap C code), fully portable across 64-bit x86/ARM/Wasm targets with no MASM, naturally parallelizable per-pixel/per-tile without shared scanline state, and closure-based voxel coloring avoids global mutable state (`vx5.colfunc`).
  - _Cons_: Original column-coherent rendering excels on single-core, low-resolution displays where vertical coherence amortizes ray stepping; brickmap 3D-DDA trades extra per-ray work for cache-friendly hierarchical skipping and straightforward multi-threading.

---

## 4. Ecosystem & Failure Modes

1. **Non-Portable Compiler Assumptions**: Hardcoded signedness (`/J`), 32-bit MASM (`V5.ASM`), and DirectDraw coupling effectively froze original Voxlap binaries on 32-bit Windows without community ports.
2. **Protocol & Format Fragmentation vs. Clean Reuse**: By keeping `.vxl` (`libvxl`, MIT) and `.kv6`/`.kvx`/`.kfa` strictly separated from the renderer, `BetterSpades`, `OpenSpades`, and `roxlap` all reuse decades of community maps and sprites while swapping rendering backends (CPU raycast, brickmap 3D-DDA, GL ES 1.1, HDR GL).
3. **Maintenance Cadence Risk**: `OpenSpades` (`0.1.3`, Jan 2019) and `BetterSpades` (`v0.1.5`, May 2021) illustrate long-tail maintenance plateaus in hobbyist C/C++ game clients—reinforcing the value of small, self-contained format crates and portable Rust/Wasm builds.

---

## 5. Sibling Research Links

- **Build Engine Lineage (Ken Silverman's 2.5D Era)**: [`eduke32-raze-and-build-engine-1995-2026-25d-portal-sector-architecture-con-fixed-point-vm-tsprite-mapster32-vulkan-moltenvk-and-buildlic-vs-gplv2-boundary-for-roc-arcade-2026.md`](./eduke32-raze-and-build-engine-1995-2026-25d-portal-sector-architecture-con-fixed-point-vm-tsprite-mapster32-vulkan-moltenvk-and-buildlic-vs-gplv2-boundary-for-roc-arcade-2026.md) — pairs `Slab6`'s `.kvx` sprite support directly with Build Engine history and licensing boundaries.
- **Modern Voxel Sandboxes (`Luanti`)**: [`luanti-510-to-5181-2024-2026-voxel-platform-mod-sandbox-sscsm-luma-flint-and-wasm-opfs-for-roc-arcade-2026.md`](./luanti-510-to-5181-2024-2026-voxel-platform-mod-sandbox-sscsm-luma-flint-and-wasm-opfs-for-roc-arcade-2026.md)
- **Deterministic Voxel Physics (`Rapier` `no_std`)**: [`rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md`](./rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md)
- **Browser-First Micro-Engines (`Bitsy` Family)**: [`bitsy-8x-microstudio-and-lowres-nx-2025-2026-browser-first-fantasy-consoles-tile-sprite-basic-microscript-single-file-html-and-vs-pico-8-tic-80-decker-for-roc-arcade-2026.md`](./bitsy-8x-microstudio-and-lowres-nx-2025-2026-browser-first-fantasy-consoles-tile-sprite-basic-microscript-single-file-html-and-vs-pico-8-tic-80-decker-for-roc-arcade-2026.md)

---

## 6. Actionable Lessons for ROC Arcade (`#28437`)

1. **Decouple Asset Formats from Renderer Architecture**: Follow the `.vxl`/`.kv6`/`.kvx` precedent—define tiny, versioned, MIT-licensed binary format parsers (like `libvxl`) that let ROC Arcade games run identically over CPU software raycasters, WebGPU/Wasm brickmap renderers, or retro GL/ES targets without locking into one backend.
2. **Adopt Clean-Room, Pure-Data Callbacks Over Global Renderer State**: `roxlap`'s closure-based replacement of `vx5.colfunc` maps naturally to Roc's pure-functional design—voxel generation, destruction, and per-face shading can be pure functions over `(x, y, z, material)` with zero global mutable state.
3. **Expose First-Class Software Scalability Knobs**: Classic Voxlap's `anginc`, `scandist`, and `vxlmip`/`kv6mip` controls give low-end and Wasm devices smooth, predictable degradation without requiring separate art assets.
4. **Never Depend on Non-Portable Assembly or Compiler Flags**: Avoid x86-only ASM hot loops or non-default `char` signedness flags; target portable SIMD / Wasm / 64-bit clean-room implementations from day one.

---

## 7. Primary Sources

- `Ericson2314/voxlap` (Portable C++/SDL Voxlap Port): <https://github.com/Ericson2314/voxlap>
- `NCrashed/roxlap` (Clean-Room Rust Voxlap Reimplementation): <https://github.com/NCrashed/roxlap>
- `vuolen/slab6-mirror` (SLAB6 `.kvx`/`.kv6` Editor Mirror): <https://github.com/vuolen/slab6-mirror>
- `bbodi/rust-voxlap-test` (Legacy 32-bit Windows Rust FFI Demo): <https://github.com/bbodi/rust-voxlap-test>
- `xtreme8000/BetterSpades` & Releases: <https://github.com/xtreme8000/BetterSpades> | <https://github.com/xtreme8000/BetterSpades/releases>
- `yvt/openspades` Releases (`0.1.3`): <https://github.com/yvt/openspades/releases>
