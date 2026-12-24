# Static Binary Recompilation: N64Recomp, XenonRecomp, ReXGlue & Arcade AOT Ports (2026)

- **Slug**: `static-binary-recompilation-n64recomp-xenonrecomp-and-arcade-aot-2026`
- **Category**: Retro Preservation, Emulation & AOT Recompilation
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Static Recompilation, Wasm & ROC Arcade Host ABI Starter](./static-recompilation-wasm-and-roc-arcade-host-abi-starter.md)
  - [Sega Model 1/2/3 & NAOMI 3D Arcade Hardware (2026)](./sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026.md)
  - [shadPS4 Core/Launcher Split, ZAR Archives & Shader Recompiler Lessons (2026)](./shadps4-core-launcher-split-zar-archives-and-shader-recompiler-lessons-for-roc-arcade-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

In **2025–2026**, **ahead-of-time (AOT) static binary recompilation** matured from a single-game experiment (_Zelda 64: Recompiled_) into a cross-architecture preservation pipeline spanning **MIPS (N64 via `N64Recomp`)**, **PowerPC (Xbox 360 via `XenonRecomp` / `ReXGlue`)**, and **Intel i960 arcade boards (Sega Model 2 _Virtua Fighter 2_ native ports)**—plus the first **WebAssembly browser recomps** ([N64Recomp](https://github.com/N64Recomp/N64Recomp), [XenonRecomp](https://github.com/hedge-dev/XenonRecomp), [Held Games N64 Recomp List 2026](https://heldgames.com/guides/n64-recompiled-games-list), [Held Games ReXGlue Guide 2026](https://heldgames.com/guides/xbox-360-recompilation-rexglue)). Unlike dynamic JIT emulators that translate guest instructions every frame, static recompilers mechanically lift original machine code into portable C/C++ (and GPU shaders into HLSL/SPIR-V), letting Clang/GCC/MSVC optimize the game as a native executable—unlocking locked native frame rates, widescreen, and high-FPS execution even on low-power handhelds and browsers.

## 2. Pipeline Architecture Across Toolchains

### 2.1 `N64Recomp` (MIPS R4300i -> Portable C + `N64ModernRuntime`)

- **Literal 1-to-1 Lifting**: Reads a ROM plus symbol/metadata tables, splitting functions into individual C functions where each MIPS instruction becomes an explicit macro on a CPU context struct (e.g., `addiu $r4, $r4, 0x20` -> `ctx->r4 = ADD32(ctx->r4, 0X20);`) ([N64Recomp README](https://github.com/N64Recomp/N64Recomp)).
- **Control Flow & Overlays**: `jal` compiles to direct C calls; branch delay slots are duplicated as needed; `jr` jump tables become C `switch` statements; indirect `jalr` calls route through `LOOKUP_FUNC(ctx->r25)(rdram, ctx)`. Relocatable overlays emit `RELOC_HI16`/`RELOC_LO16` macros so the runtime patches immediates on load without taxing every RAM access ([N64Recomp README](https://github.com/N64Recomp/N64Recomp)).
- **2026 Ecosystem Expansion**: By late 2026, N64 recompilation produced over a dozen playable native ports (including Linux ARM64 builds, New 3DS ports like _Pokémon Stadium 2_ on Nov 30, 2026, and **WebAssembly browser recomps** that run natively in browsers without an N64 emulator) ([Held Games N64 List](https://heldgames.com/guides/n64-recompiled-games-list)).

### 2.2 `XenonRecomp` / `XenosRecomp` & `ReXGlue` (Xbox 360 PowerPC -> C++ / HLSL)

- **Big-Endian & Vector Fidelity**: Built for _Unleashed Recompiled_ (_Sonic Unleashed_), `XenonRecomp` passes the PowerPC register struct and a 32-bit guest memory base pointer to each lifted C++ function, byte-swapping volatile loads/stores from big-endian to little-endian and reversing full 16-byte VMX vectors (mapping x86 AVX intrinsics and ARM64 via SIMDe) ([XenonRecomp](https://github.com/hedge-dev/XenonRecomp), [UnleashedRecomp](https://github.com/hedge-dev/unleashedrecomp/)).
- **Indirect Dispatch & Jump Tables**: Replaces an earlier 8 GB virtual allocation with a compact runtime lookup table placed directly after the valid XEX region, while `XenonAnalyse` scans `mtctr r0` + `bctr` patterns into TOML configs to emit native `switch` statements ([XenonRecomp](https://github.com/hedge-dev/XenonRecomp)).
- **SDK Productization (`ReXGlue`, 2026)**: Packages AOT recompilation atop Xenia's OS/kernel layer into a reusable SDK so community ports target Windows, Linux, and macOS with drastically lower CPU overhead than live Xenia JIT emulation ([Held Games ReXGlue](https://heldgames.com/guides/xbox-360-recompilation-rexglue)).

### 2.3 Arcade Static Recompilation (Sega Model 1/2/3 — _Virtua Fighter 2_)

- **Sega Model 2 (`i960` -> Native C++)**: In **October 2026**, _Virtua Fighter 2_ (Sega Model 2A, Intel i960) received static-recompilation native ports—including `VF2-NX-Modern` for Nintendo Switch hitting the exact **57.52 FPS** Model 2 refresh rate using a user-supplied MAME `vf2.zip`, plus desktop/Steam Deck native ports supporting up to 6× internal resolution, widescreen, and 120 FPS ([GBAtemp VF2-NX-Modern](https://gbatemp.net/threads/virtua-fighter-2-arcade.685157/), [GitHub `widescreen` topic](https://github.com/topics/widescreen)).

## 3. Trade-Offs, Failure Modes & Legal Hygiene

- **Breadth vs. Per-Game Engineering**: Emulators (MAME, Supermodel, Xenia, ares) run thousands of titles immediately; static recompilation requires per-game symbol/overlay/jump-table analysis, MMIO/OS shim hooks (e.g., XMA audio decoding in `XenonRecomp`), and game-specific high-FPS bug fixes ([XenonRecomp](https://github.com/hedge-dev/XenonRecomp), [UnleashedRecomp](https://github.com/hedge-dev/unleashedrecomp/)).
- **Self-Modifying & Unmodeled Code**: Dynamic code generation, obfuscated jump tables, or unmapped MMIO writes break purely static lifting unless backed by an interpreter fallback or manual patches.
- **Clean-Room Distribution Contract**: Reputable recompilation projects ship **zero copyrighted game assets**, verifying hashes of a user-supplied legally owned ROM/disc/MAME zip at install or launch time ([Held Games N64 List](https://heldgames.com/guides/n64-recompiled-games-list)).

## 4. Cross-Platform, Wasm & Android Implications

- **Wasm32 Browser Ports**: Because lifted C/C++ avoids runtime JIT `W^X` executable-memory restrictions, static recomps compile cleanly to **WebAssembly** (and locked-down iOS/console sandboxes) where dynarec emulators are blocked or slow ([Held Games N64 List](https://heldgames.com/guides/n64-recompiled-games-list)).
- **ARM64 & Handheld Efficiency**: Pairings like SIMDe (for VMX/SIMD translation) and standard Clang `-O3` deliver native ARM64 Android/Switch/Steam Deck performance at a fraction of JIT power draw.

## 5. Concrete Relevance to `developing-today/code` (ROC Arcade `#28437`)

- **Clean Asset/Runtime Separation**: ROC Arcade cartridges can mirror the recompilation community's crisp separation between **immutable, hash-verified asset bundles** and **portable, AOT-compiled logic modules** (native + Wasm32 without JIT).
- **Explicit State-Struct ABI**: `N64Recomp` and `XenonRecomp` prove that passing an explicit `(memory, ctx)` state struct to pure/contained functions scales to complex 3D games and enables deterministic save states, rollback, and zero-overhead Wasm execution—directly reinforcing Roc's pure-data host ABI.
- **Exact Refresh-Rate Pacing**: `VF2-NX-Modern`'s locked **57.52 Hz** Model 2 pacing is a useful reminder for ROC Arcade's host loop to support configurable fixed-step tick rates (57.52 Hz, 59.94 Hz, 60 Hz) decoupled from display VSync.

## 6. Verification & Epistemic Notes

- **Verified Facts**: `N64Recomp` instruction/overlay/relocation macros (`ADD32`, `LOOKUP_FUNC`, `RELOC_HI16`), `XenonRecomp` big-endian volatile loads, 16-byte vector reversal, SIMDe ARM64, `mtctr r0`/`bctr` jump-table TOML analysis, `UnleashedRecomp` AVX/D3D12/Vulkan requirements, `ReXGlue` SDK overview, and `VF2-NX-Modern` Oct 2026 Switch 57.52 FPS Model 2A release are verified directly from GitHub repositories and primary 2026 release coverage.
