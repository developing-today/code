# HarfRust 0.16.2, Fontations (`skrifa` 0.50), and Linebender `Parley` 0.14 vs. `cosmic-text` & HarfBuzz 15.2 (2025–2026): Memory-Safe Rust Text Shaping, Layout, and Android/Wasm Packaging for `id`, `Launchpad`, and `Super`

- **Status:** active (Researched `2026-12-26`; next refresh `2027-06-26`)
- **Lane / Category:** Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Refs:** `#20785`
- **Primary Upstream:** [`harfbuzz/harfrust` (`0.16.2`, Nov 26, 2026)](https://github.com/harfbuzz/harfrust), [`googlefonts/fontations` / `skrifa` (`0.50.0`, Nov 10, 2026)](https://docs.rs/crate/skrifa/latest), [`linebender/parley` (`0.14.0`, Dec 2, 2026)](https://crates.io/crates/parley), [`pop-os/cosmic-text` (`0.19.0`, Apr 22, 2026)](https://docs.rs/crate/cosmic-text/latest), [`harfbuzz/harfbuzz` (`15.2.0`, Nov 20, 2026)](https://github.com/harfbuzz/harfbuzz/blob/main/NEWS), [Chrome for Developers: Memory safety for web fonts](https://developer.chrome.com/blog/memory-safety-fonts)

## 1. Executive Summary & Architectural Signal

Between 2025 and late 2026, the pure-Rust text stack crossed the production-parity threshold against C/C++ FreeType and HarfBuzz. Three converging milestones reshaped text shaping and glyph extraction for native Rust UI, Android, and WebAssembly targets:

1. **FreeType retirement in Blink via Google Fonts `Fontations` (`read-fonts` + `skrifa`):** Chrome enabled Fontations for web fonts on Linux, Android, and ChromeOS in Chrome 133 (Feb 2025), expanded it to system fonts on Linux and Android in Chrome 136, and **removed FreeType from Blink in Chrome 145** ([Chrome for Developers](https://developer.chrome.com/blog/memory-safety-fonts); [Chromium Issue 40045339](https://issues.chromium.org/40045339)). Continuous fuzzing since June 2024 uncovered 39 bugs across the Rust libraries and integration layer with **zero security-critical vulnerabilities**, contrasting sharply with historical C/C++ font-parser exploits such as the high-severity `tt_face_get_paint` COLRv1 bug that took over 10 months to find.
2. **HarfBuzz parity in pure safe Rust via `HarfRust 0.16.2`:** Originally forked from `rustybuzz` to replace `ttf-parser` with `read-fonts` (avoiding duplicate font parsers for `skrifa` consumers), `harfrust 0.16.2` (Nov 26, 2026) tracks **HarfBuzz 15.2.0** with zero `unsafe` in `harfrust` itself (isolating raw casts to `bytemuck`). A December 2026 differential comparison across **6,780 shaping calls** between `harfrust main @ 61fa435` (Dec 8, 2026) and `harfbuzz main @ 7fbdeedc` (Dec 12, 2026) found **zero output differences** once equivalent post-15.2.0 fixes were aligned ([`harfbuzz/harfrust#288`](https://github.com/harfbuzz/harfrust/issues/288)).
3. **Renderer-agnostic rich layout via Linebender `Parley 0.14.0` vs. `cosmic-text 0.19.0`:** Both `parley` and `cosmic-text` now shape via `HarfRust` and parse via `Fontations`, but `parley 0.14.0` (Dec 2, 2026) stays current on `fontique`, `harfrust`, `skrifa`, and ICU4X (`icu_properties` / `icu_segmenter`) and pairs directly with [Linebender Vello Sparse Strips](./linebender-vello-sparse-strips-vello-cpu-050-vello-gpu-hybrid-and-fearless-simd-2025-2026-wasm128-no-std-and-android-2d-rendering-for-id-and-launchpad-2026.md). By contrast, `cosmic-text 0.19.0` (Apr 22, 2026) still pins **`harfrust ^0.5.0`** and **`skrifa ^0.40.0`**, creating an 11-minor-version lag on shaping security limits and `ISO/IEC 14496-22:2026` >65k-glyph support.

For **`developing-today/code`** (`id`, `Launchpad`, `Super`, and `ROC Arcade`), adopting **`parley` + `fontique` + `harfrust` + `skrifa`** (paired with `vello_cpu`/`vello_gpu` or native GPU atlases) eliminates C/C++ FreeType/HarfBuzz cross-compilation hazards across Nix, Android 16 KB page-aligned `.so` builds, and `wasm32` bundles while keeping a single audited `read-fonts` parser in the dependency graph.

## 2. 2025–2026 Evolution & Verified Release Timeline

| Date | Project / Release | Verified Milestone | Engineering Significance |
| --- | --- | --- | --- |
| Feb – Mar 2025 | Chrome 133 / [Chrome Fontations Blog](https://developer.chrome.com/blog/memory-safety-fonts) | Fontations enabled for 100% of web fonts on Linux, Android, and ChromeOS; fallback on Windows/macOS | First mass-scale browser production rollout of `read-fonts` + `skrifa` |
| 2025 (Chrome 136) | [Chromium Issue 40045339](https://issues.chromium.org/40045339) | Fontations enabled for Linux and Android system fonts | Eliminated dual FreeType/Fontations parser paths on Android and Linux |
| Apr 2026 (Chrome 145) | [Chrome Fontations Blog (updated Apr 24, 2026)](https://developer.chrome.com/blog/memory-safety-fonts) | **FreeType removed from Blink** | Confirmed long-term viability of `#![forbid(unsafe_code)]` font rasterization/extraction in production |
| Apr 22, 2026 | [`cosmic-text 0.19.0`](https://docs.rs/crate/cosmic-text/latest) | Pure-Rust multi-line layout & editing on `fontdb ^0.23`, `harfrust ^0.5.0`, `skrifa ^0.40.0`, optional `swash ^0.2.6` | Mature ergonomic API with `no_std`, but now lagging upstream `harfrust` (`0.16.2`) and `skrifa` (`0.50.0`) |
| Oct 9, 2026 | [`parley 0.12.0`](https://docs.rs/crate/parley/latest) | Split `parley_engine` low-level layout crate (`fontique 0.12`, `parlance`, `harfrust`); entered Debian DFSG NEW queue (`rust-parley-engine 0.12.0-1`, Dec 13, 2026) | Clean distro packaging and modular engine boundary |
| Nov 10, 2026 | [`skrifa 0.50.0`](https://docs.rs/crate/skrifa/latest) | `read-fonts ^0.47.0`, `yoke ^0.8.0`, `bytemuck ^1.14.0`; `glyf`/CFF/CFF2/Type 1/VARC/COLRv1/EBDT/CBDT/sbix + TrueType/PostScript/auto hinter | Complete FreeType feature parity for outline extraction, hinting, and color paint sinks |
| Nov 20, 2026 | [`HarfBuzz 15.2.0`](https://github.com/harfbuzz/harfbuzz/blob/main/NEWS) | Updated integrated HarfRust shaper to `0.16.1`; stabilized `harfbuzz-raster` & `harfbuzz-vector` API/ABI; deprecated `hb_font_set_face()` (UAF fix) | C++ HarfBuzz now treats Rust HarfRust + Fontations as first-class internal shaper/font-function backends |
| Nov 26, 2026 | [`harfrust 0.16.2`](https://crates.io/crates/harfrust) ([`CHANGELOG.md`](https://github.com/harfbuzz/harfruzz/blob/main/CHANGELOG.md)) | Tracks HarfBuzz `15.2.0` (MSRV `1.85`); unified `Buffer` + `ShaperFont`, `ISO/IEC 14496-22:2026` >65k glyphs, experimental `wasm` shaper, `no_std` tracing, `harfrust_capi` | Drop-in Rust shaping parity with C ABI bridge (`Skera` subsetting + `Skrifa` draw/paint) |
| Dec 2, 2026 | [`parley 0.14.0`](https://crates.io/crates/parley) | 8.4K SLoC, MSRV `1.96.0`, `RangedBuilder` / `TreeBuilder` / `StyleRunBuilder`, `no_std + libm`, optional `complex-scripts` dictionary breaker | Current Linebender rich-text layout engine aligned with latest `fontique` and `harfrust` |
| Dec 8–12, 2026 | [`harfbuzz/harfrust#288`](https://github.com/harfbuzz/harfrust/issues/288) | Systematic 6,780-call differential test vs. HarfBuzz `main`: **0 diffs** (all 55 diffs vs. `15.2.0` traced to post-15.2.0 fixes already ported) | Empirical proof of shaping parity on real-world and regression corpora |

## 3. Architecture & Component Boundaries

### 3.1 How HarfBuzz (C++) Maps onto the Rust Fontations + Linebender Stack

HarfBuzz's C++ codebase historically bundled six distinct responsibilities. In the Rust ecosystem, those responsibilities are cleanly factored across independent crates ([`harfbuzz/harfrust` README](https://github.com/harfbuzz/harfrust)):

| Responsibility | C/C++ Stack | Pure-Rust Stack | Safety & Boundary Notes |
| --- | --- | --- | --- |
| Font table parsing & zero-copy reading | FreeType / HarfBuzz internal | `read-fonts` (`fontations`) | Zero-copy slice views; isolates raw casts to `bytemuck` (planned migration to Rust `safe-transmute`) |
| Glyph outline extraction, hinting & color paint | FreeType (`FT_Load_Glyph`) / `harfbuzz-vector` | `skrifa 0.50.0` (`fontations`) | `#![forbid(unsafe_code)]`; `ScalerFont` -> `PathSink`, `COLR` -> `PaintSink`; `no_std + libm` |
| OpenType / AAT shaping & Unicode routines | HarfBuzz (`15.2.0`) | `harfrust 0.16.2` | Zero `unsafe` in `harfrust`; shapes in `UnitsPerEm` (caller scales); `no_std + libm` |
| Font subsetting | `harfbuzz-subset` | `skera` (`fontations`) | Exposed in C API via `harfrust_capi` `subset` feature |
| System font discovery & fallback | Fontconfig / DirectWrite / CoreText | `fontique` (`parley`) or `fontdb` (`cosmic-text`) | `fontique` integrates directly with `parley`'s `FontContext`; optional `system` feature |
| Rich paragraph layout, bidi, line-break & editing | Pango / CoreText / SkParagraph | `parley 0.14.0` (`parley_engine` + ICU4X) or `cosmic-text 0.19.0` | `parley` is renderer-agnostic; `cosmic-text` bundles optional `swash` software rasterization |
| 2D glyph rasterization & compositing | Skia / Cairo / FreeType | `vello_cpu` / `vello_gpu` (`glifo`) or GPU atlas | See [Vello Sparse Strips](./linebender-vello-sparse-strips-vello-cpu-050-vello-gpu-hybrid-and-fearless-simd-2025-2026-wasm128-no-std-and-android-2d-rendering-for-id-and-launchpad-2026.md) |

### 3.2 HarfRust `0.16.2` API, C ABI (`harfrust_capi`), and Experimental Wasm Shaper

HarfRust's late-2026 releases introduced four major architectural upgrades ([`harfbuzz/harfrust` Releases](https://github.com/harfbuzz/harfrust/releases)):

- **Unified In-Place `Buffer` & `ShaperFont`:** Replaced separate `UnicodeBuffer`/`GlyphBuffer` types and `ShaperBuilder`/`ShaperData` boilerplate with a single in-place `Buffer` (tracking `ContentType`) and `ShaperFont` constructed from `harfrust::Font` (re-exported from `read-fonts`). Creating a `ShaperFont` reads no tables up front; `GSUB`, `GPOS`, `GDEF`, and AAT (`morx`/`mort`/`kern`/`kerx`) lookups are parsed once per font and cached lazily alongside the font data.
- **Work & Memory Budgets Against Malicious Fonts:** Lookup preprocessing is bounded by work and memory budgets proportional to layout table size (shared across `GSUB`, `GPOS`, and `GDEF`), long contextual coverage arrays are read on demand, and non-advancing AAT state-machine transitions are charged against the work budget so infinite loops fail cleanly (`Buffer::allocation_successful()` / `Result<(), ShapeError>`) without hanging legitimate long runs.
- **ISO/IEC 14496-22:2026 (>65,535 Glyphs) & `FeatureVariations 1.1`:** Full support for `GSUB`/`GPOS 1.2`, `GDEF 1.4`, 24-bit coverage/class definitions, and extended lookup subtables—critical for CJK mega-fonts and unified icon/emoji collections.
- **C ABI (`harfrust_capi`) & Experimental `wasm` Shaper:** `harfrust_capi` exposes a HarfBuzz-compatible C ABI (using `cbindgen`) backed by `Skera` (`subset`), `Skrifa` (`draw`/`paint`), and `HarfRust` shaping, enabling C/C++/Zig/Roc hosts to adopt the Rust text stack behind a familiar C boundary without rewriting callers. Separately, the opt-in `wasm` Cargo feature enables HarfBuzz's experimental font-embedded WebAssembly shaper (`Shaper::Wasm`, `hr-shape --shapers=wasm,ot`), though OpenType remains the default and untrusted Wasm-table fonts require explicit sandboxing policy.

### 3.3 Parley `0.14.0` vs. `cosmic-text 0.19.0` Design Trade-Offs

| Dimension | `parley 0.14.0` (Linebender) | `cosmic-text 0.19.0` (System76 / Pop!_OS) |
| --- | --- | --- |
| **Upstream freshness** | Dec 2, 2026 (`fontique`, current `harfrust` + `skrifa`) | Apr 22, 2026 (`fontdb ^0.23`, **`harfrust ^0.5.0`**, **`skrifa ^0.40.0`**) |
| **MSRV & footprint** | MSRV `1.96.0`; 8.4K SLoC (137 KiB crate) | Lower MSRV; larger bundled crate (5.8 MB source incl. `swash`/`syntect` options) |
| **Style builders & reuse** | `RangedBuilder`, `TreeBuilder`, `StyleRunBuilder`; reusable `FontContext` & `LayoutContext` scratch buffers; re-wrap/re-align `Layout` without re-shaping | `Buffer` / `Attrs` / `AttrsList` per-span styling; integrated `Editor` and optional `syntect` syntax highlighting |
| **Complex scripts & i18n** | ICU4X (`icu_properties`, `icu_segmenter`); optional `complex-scripts` feature for dictionary-based CJK/Thai/Khmer/Lao/Myanmar breaking | `unicode-bidi`, `unicode-linebreak`, `unicode-script`, `unicode-segmentation` |
| **Rendering coupling** | Strictly renderer-agnostic (outputs positioned glyph runs for Vello, Skia, `wgpu`, etc.) | Includes optional `swash` software rasterizer + glyph cache (convenient for quick prototypes, redundant if using Vello/GPUI) |
| **`no_std` / Wasm** | `default-features = false, features = ["libm"]` (drops `system` font backend) | `no_std` supported with `default-features = false` + `libm` |

## 4. Performance, Benchmarks & Failure Modes

### 4.1 Verified Performance Signals (Distinguishing Evidence Quality)

- **HarfRust vs. HarfBuzz (Upstream Maintainer Guidance, Verified):** HarfRust maintainers explicitly caution against citing a single headline speedup percentage—performance varies by font, script, compiler, and build flags, with **similar performance on common Latin workloads** (HarfRust faster on some workloads, HarfBuzz faster on others). For apples-to-apples C ABI comparison, use the upstream `benchmark-harf` C++ harness rather than FFI-mismatched microbenchmarks ([`harfbuzz/harfrust` README](https://github.com/harfbuzz/harfrust)).
- **HarfRust AAT & Code-Size Optimizations (Upstream Release Notes):** Caching parsed `morx`/`mort`/`kern`/`kerx` subtables delivered **5–13% faster AAT shaping**, while replacing stdlib sorts with small heap/insertion sorts and returning `Option` instead of panicking reduced binary code size ([`harfbuzz/harfrust` Releases](https://github.com/harfbuzz/harfrust/releases)).
- **HarfBuzz 15.x C++ Speedups (Upstream `NEWS`):** C++ HarfBuzz is not standing still—2026 releases landed 12% faster LucidaGrande, 20% faster NotoNastaliqUrdu (`(Chain)Context` lookup fast-path + Coverage caching), and 30% faster mega variable-font drawing on GoogleSansFlex ([`harfbuzz/NEWS`](https://github.com/harfbuzz/harfbuzz/blob/main/NEWS)).
- **Binary Size & `libm` Penalty (`no_std`):** Both `parley` and `skrifa` warn that enabling `libm` instead of `std` incurs a floating-point performance penalty; on desktop/Android/Wasm with `std`, keep `std` enabled and use `libm` strictly for bare-metal or `wasm32-unknown-unknown` `no_std` targets.

### 4.2 Failure Modes, Security Hazards & Migration Gotchas

1. **Duplicate Parser Bloat (`cosmic-text` + `parley` or `ttf-parser` + `read-fonts`):** Mixing crates that pull `harfrust 0.5` + `skrifa 0.40` alongside `parley 0.14` + `harfrust 0.16` + `skrifa 0.50` compiles two incompatible versions of `read-fonts` and `harfrust` into the same binary—inflating Wasm and Android APK size. Audit with `cargo tree -d` and unify on a single `fontations` generation.
2. **Malformed Font Error Semantics:** Unlike C++ HarfBuzz (which silently falls back to a dummy shaper on malformed fonts), HarfRust returns an explicit error (`ShapeError`). Callers rendering user-supplied or untrusted fonts (e.g., `id` documents or `Launchpad` user themes) must explicitly fall back to a known-good bundled font rather than propagating fatal UI panics.
3. **No Graphite2 or System Shaper Glue:** HarfRust intentionally omits `graphite2`, CoreText, DirectWrite, FreeType, and GLib/ICU glue. Apps requiring Graphite smart-font tables (rare, mostly minority scripts) still need C++ HarfBuzz.
4. **MSRV Jump in `parley 0.14.0`:** `parley 0.14.0` requires **Rust `1.96.0+`** (and explicitly notes MSRV bumps are not treated as SemVer-breaking), whereas `harfrust 0.16.2` supports Rust `1.85+`. Pin workspace toolchains via Nix flake / `rust-toolchain.toml` (compatible with our `Rust 1.100+` baseline).
5. **Untrusted Wasm-Table Fonts (`harfrust` `wasm` feature):** Leave the experimental `wasm` shaper feature **disabled** in `id`, `Launchpad`, and `Super` unless explicitly gated by a capability policy; untrusted font-embedded Wasm modules expand attack surface unnecessarily when OpenType suffices.
6. **C++ `hb_font_set_face()` Use-After-Free:** Any legacy C/C++ or FFI consumer still wrapping HarfBuzz `< 15.2.0` should migrate off deprecated `hb_font_set_face()` to `hb_font_create()` ([`harfbuzz/NEWS`](https://github.com/harfbuzz/harfbuzz/blob/main/NEWS)).

## 5. Cross-Platform, Android, Wasm & Nix Implications

- **Android (16 KB Page Alignment & NDK Hygiene):** Shipping pure-Rust `parley` + `harfrust` + `skrifa` inside `id`'s Android `.so` eliminates native `libfreetype.so` and `libharfbuzz.so` C++ bundling, removing NDK C++ STL (`libc++_shared.so`) ABI friction and simplifying [Android 16 KB ELF `PT_LOAD` alignment checks](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md). On Android, `skrifa` can load system fonts directly from `/system/fonts` or Android's font tables with zero JNI text-shaping roundtrips.
- **WebAssembly (`wasm32` / Cloudflare Workers / Browser):** Pure-Rust compilation with `default-features = false` (disabling `system` font backends in `parley` and bundling subsetted WOFF2/TTF fonts via `skera`) produces deterministic, identical glyph placement across browser Wasm, desktop, and headless CI golden tests—something impossible when relying on OS-native CoreText/DirectWrite/Pango.
- **Nix / Hermetic Builds:** Removing `freetype`, `harfbuzz`, `fontconfig`, and `pkg-config` native build inputs speeds up cross-compilation (`x86_64-linux`, `aarch64-linux`, `aarch64-android`, `wasm32`) and keeps Cloudflare R2 Nix binary cache closures small and reproducible.
- **C ABI / Zig / Roc Interop:** For `Super`, `ROC Arcade`, or Zig hosts (such as [`libghostty-vt`](./libghostty-vt-10-nov-2026-zig-017-stable-c-abi-opaque-handles-simd128-wasm-and-feature-stripping-2026.md)), `harfrust_capi` provides a memory-safe C ABI drop-in with `Skera` subsetting and `Skrifa` outline/paint callbacks without pulling in a C++ runtime.

## 6. Concrete Relevance to `developing-today/code`

1. **`id` (Cross-Platform Editor / Client on Desktop, Android & Wasm):** Standardize on **`parley 0.14+` + `fontique` + `harfrust 0.16.2+` + `skrifa 0.50+`** paired with **`vello_cpu` / `vello_gpu`**. This aligns directly with the Linebender/Dioxus Blitz/Slint shared stack evaluated in [Vello Sparse Strips](./linebender-vello-sparse-strips-vello-cpu-050-vello-gpu-hybrid-and-fearless-simd-2025-2026-wasm128-no-std-and-android-2d-rendering-for-id-and-launchpad-2026.md), [Dioxus 0.7–0.8](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md), and [Slint 1.16–1.18](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md). Enforce `cargo tree -d` in CI to prevent `cosmic-text`'s older `harfrust 0.5` / `skrifa 0.40` from duplicating the font stack.
2. **`Launchpad` & `Super`:** Reuse `parley`'s `LayoutContext` and `FontContext` globally across views; enable `complex-scripts` only when multilingual dictionary breaking is required (keeps Wasm bundles lean). For `Super` terminal/grid rendering alongside [`libghostty-vt`](./libghostty-vt-10-nov-2026-zig-017-stable-c-abi-opaque-handles-simd128-wasm-and-feature-stripping-2026.md), `harfrust` + `skrifa` can drive monospace/ligature/color-emoji glyph shaping and atlas generation with zero C++ dependencies.
3. **Fuzzing & Malformed-Font CI Gate:** Mirror Chrome's fuzzing posture (linking with [Rust Fuzzing 2025–2026](./rust-fuzzing-2025-2026-libafl-0161-bolero-0137-and-cargo-fuzz-sand-decoupled-sanitizers-llmp-scaling-kani-unified-harnesses-and-abi-parser-fuzzing-for-id-fleet-and-roc-2026.md)) by adding a fast fuzz target over `id`'s font-fallback wrapper around `harfrust::shape` + `skrifa` to verify malformed user fonts always degrade gracefully to fallback fonts without panicking or exhausting memory.

## 7. Related Catalog Entries & Newly Queued Follow-Ups

- **Related Existing Articles:**
  - [Linebender Vello Sparse Strips (`vello_cpu` 0.5.0, `vello_gpu`, `fearless_simd`)](./linebender-vello-sparse-strips-vello-cpu-050-vello-gpu-hybrid-and-fearless-simd-2025-2026-wasm128-no-std-and-android-2d-rendering-for-id-and-launchpad-2026.md)
  - [GPUI 0.3.0 Standalone & `gpui-kit` 1.0.0 vs. Dioxus, Slint, and Tauri](./gpui-030-standalone-and-gpui-kit-100-dec-2026-rust-gpu-ui-blade-graphics-accesskit-vs-dioxus-slint-and-tauri-for-id-and-launchpad-2026.md)
  - [Slint 1.16–1.18: `wgpu` 30, Vello Renderer, Wasm, and Android Insets](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md)
  - [Dioxus 0.7–0.8 Alpha: Subsecond, Blitz/wgpu, Wasm Split, and Android 16 KB](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md)
  - [`libghostty-vt` 1.0: Zig 0.17 Stable C ABI & Wasm](./libghostty-vt-10-nov-2026-zig-017-stable-c-abi-opaque-handles-simd128-wasm-and-feature-stripping-2026.md)
  - [Android 16 KB Page-Size Enforcement (2025–2027) & Rust/Zig `.so` Packaging](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
  - [Rust Fuzzing 2025–2026 (`LibAFL`, `Bolero`, `cargo-fuzz`)](./rust-fuzzing-2025-2026-libafl-0161-bolero-0137-and-cargo-fuzz-sand-decoupled-sanitizers-llmp-scaling-kani-unified-harnesses-and-abi-parser-fuzzing-for-id-fleet-and-roc-2026.md)
- **Newly Queued Research Candidates (Lane 3):**
  1. **Trifecta Tech Memory-Safe C ABI Replacements (`zlib-rs` / `libz-rs-sys`, `bzip2-rs`, `ntpd-rs`) vs. `zlib-ng` / `libdeflate` / `flate2`** for Nix, R2, and `id`/`Fleet` builds.
  2. **Pure-Rust GPU & SIMD Compute (`Burn` + `CubeCL` vs. `Candle` / `ort` ONNX Runtime)** across Vulkan/WebGPU/Android/CPU.
  3. **ICU4X `2.x` (`icu_segmenter`, `icu_properties`, `baked` data) & `skera` Font Subsetting** for Wasm binary-size budgets in `id` and `Launchpad`.
  4. **`rustls` + `aws-lc-rs` vs. `graviola` & Post-Quantum `X25519MLKEM768`** cross-compilation and FIPS/Android/Nix ABI tradeoffs.
