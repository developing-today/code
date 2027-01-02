# CRT Shaders, Integer Scaling & Pixel-Art Presentation on WebGL2/WebGPU

- **Status**: `r2` (Deep Research Promotion)
- **Lane**: Lane 1 — Games & Engines (`am-catalog-promotion-124951`, promoted from `research-library-lane1-b015-v1`)
- **Last Verified**: `2026-12-27`
- **Next Refresh**: `2027-03-01`
- **Tracking**: `Refs #20785`, `Refs #28437`

## Executive Summary

Presenting low-resolution arcade and fantasy-console framebuffers (`128x128`, `160x160`, `240p`, `320x240`, vertical `224x288` shmups) on modern high-DPI OLED/LCD displays without pixel shimmer, uneven scanlines, or smeared bilinear blur requires separating **logical game rendering** from **host-owned display presentation**. This promotion evaluates four presentation modes—strict integer scaling, sharp-bilinear (`sharp-bilinear-simple`), area-weighted `pixellate`, and single-pass vs. multi-pass CRT shaders (`crt-geom`, `crt-lottes`, `crt-royale`, `crt-perfect`)—across WebGPU (`WGSL`), WebGL2, and Android mobile GPUs, and defines a battery-safe, accessibility-compliant presentation contract for the ROC Arcade host.

## Architecture & Pixel-Perfect Canvas Mechanics

### 1. Physical Device Pixel Acquisition (`devicePixelContentBoxSize`)

Naive `canvas.width = Math.round(rect.width * window.devicePixelRatio)` frequently misses the browser compositor's actual backing-store allocation by 1 physical pixel at fractional DPI scales (`1.25x`, `1.5x`, `2.625x` on Android) or subpixel CSS layout offsets, causing subtle resampling blur across the entire viewport.

- **Verified fact**: `ResizeObserverEntry.devicePixelContentBoxSize` reports the exact physical device pixel dimensions (`inlineSize`, `blockSize`) allocated by the browser after layout and before paint ([MDN Web Docs](https://developer.mozilla.org/en-US/docs/Web/API/ResizeObserverEntry/devicePixelContentBoxSize)).
- **Verified fact**: Browser support covers Chrome 84+, Edge 84+, Firefox 108+, Chrome Android 84+, Firefox for Android 108+, Samsung Internet 14+, and Android WebView 84+, while **Safari (desktop and iOS) and WebView on iOS do not support `devicePixelContentBoxSize`** ([MDN Web Docs](https://developer.mozilla.org/en-US/docs/Web/API/ResizeObserverEntry/devicePixelContentBoxSize)).
- **Fallback pattern**: Observe the canvas element directly (not `window.resize`) with `{ box: "device-pixel-content-box" }` when available, and fall back on Safari/WebKit to `Math.round(contentBoxSize * window.devicePixelRatio)` paired with re-registered `matchMedia` DPR listeners ([Ching Hui Chang, Oct 2026](https://www.chinghuihui.dev/blog/why-is-my-canvas-blurry)).

### 2. Scaling & Presentation Algorithms Compared

| Mode                                                           | Core Mechanism                                                                                                  | Non-Integer Aspect Handling                                             | Scanline / Mask Uniformity                                | Relative Mobile GPU Cost                                                                  | Best Fit                                            |
| -------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------- | --------------------------------------------------------- | ----------------------------------------------------------------------------------------- | --------------------------------------------------- |
| **Strict Integer Scaling**                                     | Nearest-neighbor upscale by `floor(dst / src)`                                                                  | Exact square pixels; letterboxed / pillarboxed borders                  | Exact (zero moire)                                        | Lowest (1 texture fetch)                                                                  | Pure pixel-art, accessibility, low-power            |
| **Sharp Bilinear (`sharp-bilinear-simple`)**                   | Per-axis integer prescale (`floor(dst_x/src_x)`, `floor(dst_y/src_y)`) in vertex shader, then 1 bilinear sample | Eliminates pixel wobble; minimal edge softening; fills viewport cleanly | Good without scanlines; subtle shimmer with 1px scanlines | Very low (1 pass, trivial ALU)                                                            | Default full-viewport mobile / web scaling          |
| **Area-Weighted `pixellate`**                                  | Computes exact texel-to-pixel coverage box in fragment shader                                                   | Crisp non-integer scaling across arbitrary aspect ratios                | Good without scanlines                                    | Moderate (higher ALU than sharp-bilinear)                                                 | Non-square PAR (`4:3` / `8:7`) correction           |
| **Single-Pass CRT (`crt-geom` / `crt-easymode` / `crt-mini`)** | Analytic scanline Gaussian + aperture grille / slot mask + optional curvature in 1 fragment pass                | Usable at non-integer scales if curvature/scanline width is bandlimited | High at integer scales; risk of moire below 1080p         | Moderate (tile-friendly on Adreno/Mali)                                                   | Opt-in retro CRT mode on desktop & mid-range mobile |
| **Multi-Pass CRT (`crt-royale` / `crt-lottes` bloom)**         | Separate phosphor mask, halation, horizontal/vertical blur, and bloom passes over offscreen FBOs                | Requires >=1440p physical resolution to resolve phosphor triads cleanly | Best analog fidelity at 1440p/4K                          | High (multiple full-screen FBO round-trips; heavy tile-RAM bandwidth on mobile TBDR GPUs) | Desktop 1440p/4K WebGPU only                        |

### 3. Libretro `slang-shaders` Pipeline & Licensing Constraints

- **Verified fact**: Libretro's `slang-shaders` specification defines multi-pass filter chains starting from a core input texture (with optional finite-impulse-response frame history and no power-of-two texture padding), compiled via `glslang` from `#version 450` or `#version 310 es` (`mediump` recommended for mobile), binding all UBOs and `sampler2D` resources in descriptor set `#0` ([libretro/slang-shaders](https://github.com/libretro/slang-shaders)).
- **Verified fact**: Shader licensing in `libretro/slang-shaders` is **heterogeneous per file**—for example, `pixel-art-scaling/sharp-bilinear.slangp` (Themaister) and `sharp-bilinear-scanlines.slangp` (rsn8887) are **public domain**, whereas `crt/crt-easymode.slangp` is **GPL** ([Kairo third-party shader audit](https://github.com/MrJackSpade/Kairo/blob/main/third_party/slang-shaders/README.md)). Any permissive Apache-2.0/MIT host must audit per-shader licenses or author clean-room WGSL implementations.
- **Verified fact**: `rsn8887/Sharp-Bilinear-Shaders` improves on upstream `sharp-bilinear` by computing horizontal and vertical integer prescale factors independently in the vertex shader (fixing aspect distortion on vertical `tate` shmups) and runs at a steady 60 fps at 1080p even on Raspberry Pi 3 hardware ([rsn8887/Sharp-Bilinear-Shaders](https://github.com/rsn8887/Sharp-Bilinear-Shaders)).

## Mobile GPU Performance & Failure Modes

### Benchmarks & Author Claims

- **Author-reported benchmark (`perfect-retroshaders`, single-pass GLSL/Slang)**: On the author's reference GPU, `pixel-perfect` defaults took **4.3 ms** (26% of a 60 Hz frame budget) vs. `pixellate` at **12.3 ms** (74%), while `crt-mini` took **8.0 ms** (48%) and full `crt-perfect` with all features enabled reached **15.0 ms** (90%) ([sinedied/perfect-retroshaders](https://github.com/sinedied/perfect-retroshaders)). Treat these relative ratios as indicative rather than universal across mobile SoCs; on-device Android profiling (Mali-G68 / Adreno 650+) is still required.
- **TBDR Bandwidth Penalty on Mobile**: Mobile GPUs (Qualcomm Adreno, ARM Mali, Apple GPU) use tile-based deferred rendering (TBDR). Multi-pass CRT shaders like `crt-royale` flush intermediate high-precision (`rgba16float`) bloom/halation textures to DRAM between passes, spiking memory bandwidth, thermals, and battery drain compared to a single-pass WGSL fragment shader that stays inside on-chip tile memory.

### Key Failure Modes

1. **Scanline Moire & Uneven Pixel Weight**: Applying hard binary scanlines at non-integer vertical scales (e.g., `240p` scaled to `1080p` = `4.5x`) creates visible banding every second scanline. Mitigation: snap scanline phase to integer scale or use bandlimited Gaussian scanline profiles.
2. **OLED Subpixel Fringing**: RGB phosphor aperture-grille masks assume standard RGB stripe LCD subpixels; on PenTile Diamond OLED mobile panels, 1-pixel RGB masks produce color fringing and luminance loss. Mitigation: default mobile CRT mode to monochrome scanlines + subtle vignette, keeping RGB subpixel masks opt-in for desktop 4K.
3. **sRGB / Linear Gamma Mismatch**: Computing scanline attenuation or sharp-bilinear blending in gamma-encoded `sRGB` darkens midtones and exaggerates dark-on-light aliasing. Mitigation: sample from an `rgba8unorm-srgb` texture (hardware sRGB-to-linear decode) and render to a `bgra8unorm-srgb` / `rgba8unorm-srgb` WebGPU swapchain, or apply explicit `pow(c, 2.2)` / `pow(c, 1/2.2)` conversion in WGSL.
4. **Accessibility & Motion/Contrast Degradation**: Curvature, phosphor flicker, and heavy scanlines reduce text contrast and can trigger visual fatigue or photosensitive discomfort. Per [UX Mobile & Accessibility](../crosscutting/ux-mobile-accessibility.md), presentation must default to **Sharp Bilinear** (zero curvature, zero flicker, zero scanlines) with an explicit, persistent **High-Contrast / Integer Clean** toggle that bypasses all CRT post-processing and respects `prefers-reduced-motion`.

## Fact vs. Claim vs. Speculation

- **Verified facts**: `devicePixelContentBoxSize` browser support matrix (supported in Chromium/Firefox/Android WebView, unsupported in Safari/iOS WebKit); `libretro/slang-shaders` descriptor-set `#0` / no-POT-padding / `#version 310 es` specification; per-file heterogeneous licensing across `slang-shaders`; `rsn8887` independent X/Y vertex-stage integer prescale mechanics; WebGPU explicit pipeline/WGSL architecture ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/ResizeObserverEntry/devicePixelContentBoxSize), [libretro/slang-shaders](https://github.com/libretro/slang-shaders), [WebGPU Explainer](https://dev.to/biomathcode/webgpu-explained-the-browsers-new-graphics-and-compute-engine-1cld)).
- **Vendor / author claims**: `sinedied/perfect-retroshaders` GPU millisecond timings (`4.3 ms` `pixel-perfect` vs. `12.3 ms` `pixellate` vs. `15.0 ms` `crt-perfect`) and `rsn8887` Raspberry Pi 3 1080p 60 fps figures are author-reported measurements on specific hardware, not independent cross-GPU Android benchmarks.
- **Speculation / forward design**: A clean-room 2-tier WGSL presentation library (`Tier 0`: integer / sharp-bilinear; `Tier 1`: single-pass bandlimited scanline + optional vignette) will likely stay under `1.5 ms` per frame at 1080p on mid-range 2026 Android WebGPU devices, but requires empirical GPU timestamp-query verification inside the ROC Arcade harness.

## Concrete Relevance to `developing-today/code`

- **Roc (`ROC Arcade` host & 298-game catalog)**: Keep every Roc game cartridge 100% shader-agnostic—cartridges output a fixed logical framebuffer (e.g., `256x240`, `320x240`, or vertical `224x288`), while the host owns `devicePixelContentBoxSize` sizing, integer/sharp-bilinear scaling, and opt-in CRT post-processing. Pairs directly with [Kage vs. WGSL 2D Arcade Shaders](../games-and-engines/kage-vs-wgsl-2d-arcade-shaders-starter.md).
- **`Launchpad` (Web/Wasm & Android shell)**: Implement a single shared WGSL presentation pipeline (`wgpu` native + WebGPU web, with GLSL ES 3.00 WebGL2 fallback) offering four user-selectable presets: `Sharp Bilinear (Default)`, `Integer Clean`, `CRT Lite (Single-Pass)`, and `High-Contrast Accessible`.
- **`Super` (Desktop & Studio Inspector)**: Expose live integer-scale grid overlay, PAR (`1:1`, `4:3`, `8:7`) toggles, and optional desktop-only multi-pass CRT preview without shipping heavy multi-pass FBO chains to mobile bundles.
- **`id` & `Fleet`**: Persist user display preset and accessibility preferences (`presentation_mode`, `reduce_motion`, `par_override`) in `id` user preferences so `Launchpad` restores identical display ergonomics across browser, desktop, and Android without server round-trips.

## Related Catalog Entries

- [Kage vs. WGSL 2D Arcade Shaders](../games-and-engines/kage-vs-wgsl-2d-arcade-shaders-starter.md)
- [MiSTer FPGA & Analogue Pocket `openFPGA`](../topics-concepts/mister-fpga-openfpga-arcade-hardware-preservation.md)
- [Godot 4 Web/Wasm32 & Android Export Pipelines](../software-tools/godot4-web-wasm-android-export-pipeline.md)
- [UX Mobile & Accessibility](../crosscutting/ux-mobile-accessibility.md)

## Primary Sources

- [MDN Web Docs — `ResizeObserverEntry.devicePixelContentBoxSize`](https://developer.mozilla.org/en-US/docs/Web/API/ResizeObserverEntry/devicePixelContentBoxSize)
- [libretro/slang-shaders — Slang Shader Specification (GitHub)](https://github.com/libretro/slang-shaders)
- [rsn8887/Sharp-Bilinear-Shaders — Independent X/Y Prescale & Pixel Wobble Mitigation (GitHub)](https://github.com/rsn8887/Sharp-Bilinear-Shaders)
- [sinedied/perfect-retroshaders — Single-Pass Pixel-Perfect & CRT Shader Benchmarks (GitHub)](https://github.com/sinedied/perfect-retroshaders)
- [Ching Hui Chang — Why Is My Canvas Blurry? (`devicePixelContentBoxSize` & Safari Fallback, Oct 2026)](https://www.chinghuihui.dev/blog/why-is-my-canvas-blurry)
- [MiSTer-devel/Arcade-Psikyo_MiSTer — CRT & Rotation Scaling Reference (GitHub)](https://github.com/MiSTer-devel/Arcade-Psikyo_MiSTer)

## Living Roc Host ABI Cross-Reference

Browser WebGL2/WebGPU pixel-art presentation pipelines and ROC Arcade cartridges under `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `594f7369d4a1`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
