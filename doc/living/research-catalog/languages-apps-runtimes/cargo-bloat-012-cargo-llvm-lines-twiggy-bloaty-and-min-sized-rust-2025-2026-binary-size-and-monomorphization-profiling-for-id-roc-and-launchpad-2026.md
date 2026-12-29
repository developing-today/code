# `cargo-bloat` (`0.12.1`), `cargo-llvm-lines` (`0.4.48`), `twiggy`, `bloaty`, and `min-sized-rust` (2025–2026): Native, Wasm, and Android Binary-Size and Monomorphization Profiling for `id`, Roc, and `Launchpad`

- **Catalog lane**: Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Tracking issue**: Refs #20785
- **Last verified**: 2026-12-29
- **Primary targets**: `id` (native Rust binaries, Android `.so` JNI/UniFFI artifacts, and Wasm modules), Roc host/platform shims, and `Launchpad` polyglot native artifacts

## 1. Executive Summary

Binary-size regressions in Rust, Wasm, and polyglot native workspaces rarely come from one cause. A 15 MB binary jump can originate in LLVM IR monomorphization explosion (`serde`, async futures, iterator combinators), `.text` codegen from a single transitive crate, `.rodata` embedded tables (Unicode/ICU, regex DFAs, timezone data, TLS roots), or unstripped DWARF/eh_frame metadata. No single profiler sees all four layers cleanly:

- **`cargo-bloat` (`0.12.1`)** ([crates.io](https://crates.io/crates/cargo-bloat), [XERJ Dec 2026 audit](https://xerj.org/rust/cargo-bloat-rust-binary-size-analyzer)) attributes `.text` machine-code size by function and crate for **ELF, Mach-O, and PE** binaries, with JSON output for CI budgets—but explicitly **does not support WebAssembly** and treats crate attribution as heuristic guesswork.
- **`cargo-llvm-lines` (`0.4.48`)** ([GitHub](https://github.com/dtolnay/cargo-llvm-lines)) measures **unoptimized LLVM IR lines and instantiation counts** per generic function before optimization, pinpointing monomorphization bloat that simultaneously slows compilation, spikes compiler RAM, and bloats `.text`.
- **`twiggy`** ([rustwasm.github.io/twiggy](https://rustwasm.github.io/twiggy/), [ICSE 2026 Node/Wasm study](https://dlehmann.eu/publications/NodeWasmStudy-icse2026.pdf)) is a call-graph size profiler built specifically for **`.wasm`** modules, exposing retained sizes (`dominators`), retention paths (`paths`), generic instantiations (`monos`), and unreferenced dead code (`garbage`).
- **`bloaty`** ([google/bloaty](https://github.com/google/bloaty)) parses **ELF, Mach-O, PE/COFF, and WebAssembly** plus DWARF debug info to attribute **both file size and VM (resident) size** across sections, symbols, compile units, and inlines—catching `.rodata`, `.data.rel.ro`, and mixed **Rust + C/C++/Zig/Roc** bloat invisible to `cargo-bloat`.
- **`min-sized-rust`** ([johnthagen/min-sized-rust](https://github.com/johnthagen/min-sized-rust)) catalogs the stable Cargo profile levers (`opt-level = "z"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`) and nightly `build-std` / `panic_immediate_abort` / `-Z location-detail=none` knobs, alongside deployment trade-offs (separate symbolization vs. stripping, and why UPX fails on Android and shared-page Linux services).

## 2. Tool Comparison Matrix

| Tool                          | Supported Formats          | Primary Signal                          | Multi-Language / Mixed ABI    | Key Blind Spot                                                          | Best Fit in `developing-today/code`                                      |
| ----------------------------- | -------------------------- | --------------------------------------- | ----------------------------- | ----------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| `cargo-bloat` (`0.12.1`)      | ELF, Mach-O, PE            | `.text` bytes per symbol & crate        | Rust-focused                  | No `.wasm`, no `.rodata`/data sections; crate attribution is heuristic  | Fast per-PR `.text` budgets on `id` native CLIs and Linux/macOS services |
| `cargo-llvm-lines` (`0.4.48`) | LLVM IR (`.ll`)            | Pre-opt IR lines & generic copies       | Rust (`rustc` IR)             | Root crate only by default unless `-p` or `LTO=fat` is used             | Diagnosing slow compile times + monomorphization in `id` crates          |
| `twiggy`                      | WebAssembly (`.wasm`)      | Call-graph shallow & retained size      | Rust/C/Zig/Roc `.wasm`        | `.wasm` only; requires `debug = true` or name section for best symbols  | Browser & Cloudflare Workers `.wasm` modules before `wasm-opt`           |
| `bloaty`                      | ELF, Mach-O, PE/COFF, Wasm | File size & VM size across all sections | Full (Rust, C, C++, Zig, Roc) | Heavier C++ build/install; needs unstripped debug info for CU/inlines   | Android `.so` (`arm64-v8a`), `.rodata` audits, Roc+Rust+Zig linked hosts |
| `min-sized-rust`              | Cargo / `rustc` config     | Link-time, codegen, and `std` reduction | Rust targets                  | Size-first flags can hurt hot-loop throughput vs. `opt-level = 3` + PGO | Release profile templates for `id` mobile, Wasm, and edge binaries       |

## 3. Deep Dive: Each Tool and Its 2025–2026 Operational Nuances

### 3.1 `RazrFalcon/cargo-bloat` (`0.12.1`)

`cargo-bloat` (`0.12.1`, MIT license, ~1,388 SLoC, ~472k crates.io downloads as of Dec 2026) inspects compiled binaries directly and ranks the largest `.text` functions or owning crates ([crates.io](https://crates.io/crates/cargo-bloat), [XERJ Dec 2026 audit](https://xerj.org/rust/cargo-bloat-rust-binary-size-analyzer)).

- **Core commands**:
  - `cargo bloat --release -n 25`: top 25 functions by `.text` percentage and byte size.
  - `cargo bloat --release --crates -n 20`: aggregates `.text` by dependency crate.
  - `cargo bloat --release --filter serde --message-format json`: machine-readable output suitable for CI diffing.
  - `cargo install cargo-bloat --no-default-features`: drops the `regex` dependency if `--filter` regex matching is unnecessary.
- **Critical caveats**:
  - **`.text` only**: Large static lookup tables (`unic_ucd`, `regex` DFAs, embedded assets via `include_bytes!`, TLS root bundles) live in `.rodata` and do **not** show up in `cargo-bloat`'s function table. Pair it with `bloaty -d sections,symbols` whenever total file size diverges from `.text` size.
  - **Heuristic crate attribution**: With LTO and cross-crate inlining enabled, symbols can be attributed to the caller crate or `[Unknown]`. Treat `--crates` as directional triage, not exact accounting.
  - **No WebAssembly**: Upstream explicitly declines `.wasm` support and directs Wasm builds to `twiggy`.

### 3.2 `dtolnay/cargo-llvm-lines` (`0.4.48`)

`cargo-llvm-lines` (`0.4.48`, dual Apache-2.0 / MIT) counts lines of unoptimized LLVM IR emitted by `rustc` and the number of monomorphized copies per generic function ([GitHub](https://github.com/dtolnay/cargo-llvm-lines)).

- **Why it catches what binary profilers miss**: LLVM's optimizer often merges or inlines redundant generic instantiations before final codegen, hiding why `cargo build --release` took 45 seconds and 6 GB of RAM. `cargo-llvm-lines` measures the IR **before** LLVM spends time optimizing it, making it the primary diagnostic for monomorphization bloat in `serde` derive chains, `tokio`/`axum` future combinators, and generic trait bounds.
- **The workspace multi-crate trap**: By default, `cargo llvm-lines` only inspects the **root crate** being compiled. For a workspace like `developing-today/code`, either:
  1. Target a specific library crate with `cargo llvm-lines -p <crate> --lib`, or
  2. Force full dependency-graph codegen into the final crate with `CARGO_PROFILE_RELEASE_LTO=fat cargo llvm-lines --release`.
- **Standalone IR inspection**: `cargo llvm-lines --files target/release/deps/*.ll` can analyze pre-emitted `--emit=llvm-ir` files in CI without recompiling.
- **Classic refactoring pattern ("momorphization" / inner non-generic shim)**: Replace `fn send<P: AsRef<Path>>(p: P)` with a tiny inline generic wrapper delegating to `fn send_inner(p: &Path)`. This collapses `N` IR instantiations to `1` with zero runtime overhead.

### 3.3 `rustwasm/twiggy` for WebAssembly Modules

For `.wasm` artifacts targeting browsers, Cloudflare Workers, or embedded Wasm runtimes, `twiggy` builds a directed call/reference graph directly from the WebAssembly binary ([rustwasm.github.io/twiggy](https://rustwasm.github.io/twiggy/)).

- **High-signal subcommands**:
  - `twiggy top -n 20 app.wasm`: shallow byte size of the largest items (functions, data segments, custom sections).
  - `twiggy dominators app.wasm`: **retained size**—how many bytes disappear if a single root function or dependency is removed. This is the single most actionable view when deciding whether a crate (e.g., `chrono` vs. `jiff`, or `serde_json` vs. a custom parser) is worth its Wasm weight.
  - `twiggy paths app.wasm <item>`: explains _why_ an unexpected symbol (such as `core::fmt::float` or `regex`) survived dead-code elimination.
  - `twiggy monos app.wasm`: lists generic function instantiations in `.wasm`, mirroring `cargo-llvm-lines` at the Wasm bytecode level.
  - `twiggy garbage app.wasm`: identifies unreferenced bytes before running `wasm-opt`.
- **Pipeline order**: Run `twiggy` on the **unstripped, pre-`wasm-opt`** `.wasm` (with `debug = true` in a profiling profile so DWARF/name sections are intact), fix the root cause in Rust/Roc, and only then run Binaryen `wasm-opt -Oz` and `wasm-split` as detailed in [Binaryen `wasm-opt` (125–134a) and `wasm-split`](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md).

### 3.4 `google/bloaty` for Polyglot Native, `.rodata`, and Android `.so`

`bloaty` (`google/bloaty`) is the ground-truth size profiler when a binary mixes **Rust, C/C++, Zig, or Roc** object files or when `.rodata` / `.eh_frame` / relocation tables dominate ([GitHub](https://github.com/google/bloaty)).

- **File size vs. VM size**: `bloaty` reports both **FILE SIZE** (disk / APK download impact) and **VM SIZE** (resident memory mapped at runtime). Stripped `.debug_*` sections have zero VM size, whereas `.bss` has zero file size and non-zero VM size; `.rodata` and `.data.rel.ro` impact both.
- **Essential invocations**:
  - `bloaty app.so -d sections,symbols`: separates `.text`, `.rodata`, `.eh_frame`, `.rela.dyn`, and `.dynstr` before diving into symbols.
  - `bloaty --debug-file=app.unstripped.so app.stripped.so -d compileunits,symbols`: profiles a **production-stripped** Android `.so` or Linux binary while resolving DWARF compile units and inlined functions from the matching unstripped debug artifact.
  - `bloaty new.so -- old.so -d sections,symbols`: built-in diff mode for PR size-regression checks.
- **Android 16 KB page-size interaction**: On Android NDK r28+ targets enforcing 16 KB ELF `PT_LOAD` alignment, padding between loadable segments can add 16–48 KB per `.so` even when `.text` shrinks; `bloaty -d segments,sections` makes segment padding immediately visible alongside the rules in [Android 16 KB Page-Size Enforcement (2025–2027)](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md).

### 3.5 `johnthagen/min-sized-rust` Profile Levers and Trade-Offs

The `min-sized-rust` playbook ([GitHub](https://github.com/johnthagen/min-sized-rust), [Module Jan 2026 embedded comparison](https://www.module.today/embedded-systems/rust-vs-zig-embedded-systems-borrow-checker-2026)) separates safe stable optimizations from nightly/specialized levers:

1. **Stable Cargo profile (`[profile.release-small]`)**:
   ```toml
   [profile.release-small]
   inherits = "release"
   opt-level = "z"       # optimize for size; benchmark vs "s" (sometimes smaller due to less aggressive unrolling)
   lto = "fat"           # cross-crate dead-code elimination & constant propagation
   codegen-units = 1     # better whole-program optimization at the cost of slower release builds
   panic = "abort"       # drops unwinding tables (.eh_frame / .gcc_except_table)
   strip = "symbols"     # or separate debuginfo via split-debuginfo / objcopy before stripping
   ```
2. **Nightly `build-std` levers (for Wasm, embedded, and size-critical edge binaries)**:
   - `cargo +nightly build -Z build-std=std,panic_abort -Z build-std-features="optimize_for_size" --target <triple> --release` recompiles prebuilt `libstd` with the same size flags.
   - Adding `-Z build-std-features=panic_immediate_abort` and `-Z location-detail=none` strips panic formatting (`core::fmt`) and source `file:line:col` strings from `libstd`, frequently cutting small binaries and Wasm modules by 30–60%.
   - **Trade-off**: `panic_immediate_abort` removes human-readable panic messages; keep it off for server daemons that rely on panic hooks/crash dumps, or pair stripped binaries with out-of-band symbol archives.
3. **What to avoid**:
   - **Do NOT use `-C prefer-dynamic`**: Rust has no stable ABI; dynamically linking `libstd.so` breaks portability across compiler versions.
   - **Do NOT use UPX (`upx --best --lzma`) on production Android or Linux services**: Although UPX shrinks on-disk ELF/PE files by 50–70%, it breaks OS shared-page demand paging (increasing RSS per process), triggers false positives on Windows/enterprise AV scanners, and conflicts with Android APK/Play Store packaging and uncompressed native-library alignment.
   - **Do NOT blindly replace `opt-level = 3` + PGO on hot backend binaries**: For CPU-bound servers (`id` backend, Roc compiler), `opt-level = "z"` disables vectorization and aggressive inlining; reserve `"z"`/`"s"` for Wasm, Android `.so`, and CLI/edge distribution, while keeping PGO/BOLT for throughput-critical native daemons ([Cargo PGO and LLVM BOLT for Rust](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md)).

## 4. Recommended Workflow for `developing-today/code` (`id`, Roc, Android, `Launchpad`)

1. **Separate debug info before stripping**: Never ship `strip = true` without archiving unstripped `.dSYM` / `.debug` / `gsym` artifacts by Build-ID so production stack traces remain symbolizable via `blazesym` ([`blazesym`, `symbolic`, and `rust-minidump`](./blazesym-symbolic-and-rust-minidump-2025-2026-stripped-release-symbolization-gsym-and-crash-dumps-for-id-and-launchpad-2026.md)).
2. **Adopt a 3-stage CI size-profiling ladder**:
   - **Stage A (Compile-time & monomorphization)**: Run `CARGO_PROFILE_RELEASE_LTO=fat cargo llvm-lines --release` (or per-crate `-p`) when a PR adds heavy derive macros, async layers, or generic traits—especially alongside `cargo-hakari` workspace-hack feature unification ([`cargo-hakari` and `cargo-llvm-cov`](./cargo-hakari-0939-and-cargo-llvm-cov-091-2025-2026-workspace-hack-feature-unification-mcdc-branch-coverage-and-nextest-sccache-hygiene-for-developing-today-code-2026.md)).
   - **Stage B (Target-specific attribution)**:
     - Native Linux/macOS/Windows binaries (`id`, `Launchpad` CLIs): `cargo bloat --release --crates --message-format json` for `.text` regressions, plus `bloaty new -- old -d sections,symbols` when total binary size diverges from `.text`.
     - Android JNI/UniFFI `.so` libraries: `bloaty --debug-file=<unstripped.so> <stripped.so> -d segments,sections,compileunits` paired with R8 DEX shrinking on the Kotlin/Java side ([Android R8 Full Mode and ART DEX Layout Optimization](./android-r8-full-mode-repackageclasses-and-art-dex-layout-optimization-for-id-android-2026.md)).
     - WebAssembly modules (browser/Cloudflare): `twiggy dominators` + `twiggy monos` on unstripped `.wasm`, followed by `wasm-opt -Oz`.
   - **Stage C (Release packaging gate)**: Record final stripped binary + compressed artifact sizes in release pipelines (`cargo-dist` or Nix/R2 builds; see [`cargo-dist` (0.29–0.34) vs. Nix/R2](./cargo-dist-029-to-034-2025-2026-astral-fork-merge-dist-linkage-abi-auditing-ci-release-pipelines-and-vs-nix-r2-for-developing-today-code-2026.md)).
3. **Roc host & polyglot shims**: When Roc platforms link Rust or Zig host libraries into a single binary, `cargo-bloat` cannot attribute Roc/Zig object files cleanly. Use `bloaty -d compileunits,symbols` on the linked unstripped host binary to distinguish Roc-generated LLVM codegen from Rust `libstd` or Zig runtime overhead.

## 5. Related Catalog Articles

- [Binaryen `wasm-opt` (125–134a): Wasm 3.0, Stack Switching, Wide Arithmetic, FP16 SIMD, and `wasm-split`](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md)
- [`blazesym`, `symbolic`, and `rust-minidump` (2025–2026): Stripped Release Symbolization, `gsym`, and Crash Dumps for `id` and `Launchpad`](./blazesym-symbolic-and-rust-minidump-2025-2026-stripped-release-symbolization-gsym-and-crash-dumps-for-id-and-launchpad-2026.md)
- [Cargo PGO and LLVM BOLT for Rust (2025–2026): Profile-Guided Post-Link Optimization and CI Trade-Offs](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md)
- [`cargo-hakari` (0.9.39) and `cargo-llvm-cov` (0.9.1) (2025–2026): Workspace-Hack Feature Unification, MC/DC Coverage, and `nextest`/`sccache` Hygiene](./cargo-hakari-0939-and-cargo-llvm-cov-091-2025-2026-workspace-hack-feature-unification-mcdc-branch-coverage-and-nextest-sccache-hygiene-for-developing-today-code-2026.md)
- [Android R8 Full Mode, `repackageclasses`, and ART DEX Layout Optimization for `id` Android](./android-r8-full-mode-repackageclasses-and-art-dex-layout-optimization-for-id-android-2026.md)
- [Android 16 KB Page-Size Enforcement (2025–2027): NDK r28 ELF `PT_LOAD`/`RELRO` Alignment and Rust/Zig `.so` Packaging](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
- [`cargo-dist` (0.29–0.34) (2025–2026): Astral Fork Merge, `dist` Linkage/ABI Auditing, CI Release Pipelines, and vs. Nix/R2](./cargo-dist-029-to-034-2025-2026-astral-fork-merge-dist-linkage-abi-auditing-ci-release-pipelines-and-vs-nix-r2-for-developing-today-code-2026.md)

## 6. Primary Sources

- `RazrFalcon/cargo-bloat` (`0.12.1`) — [crates.io/crates/cargo-bloat](https://crates.io/crates/cargo-bloat)
- XERJ Rust Crate Audit (Dec 27, 2026) — [cargo-bloat: Rust Binary Size Analyzer](https://xerj.org/rust/cargo-bloat-rust-binary-size-analyzer)
- `dtolnay/cargo-llvm-lines` (`0.4.48`) — [github.com/dtolnay/cargo-llvm-lines](https://github.com/dtolnay/cargo-llvm-lines)
- `rustwasm/twiggy` — [rustwasm.github.io/twiggy](https://rustwasm.github.io/twiggy/)
- Lehmann et al., ICSE 2026 — [Node/Wasm Empirical Study (PDF)](https://dlehmann.eu/publications/NodeWasmStudy-icse2026.pdf)
- `google/bloaty` — [github.com/google/bloaty](https://github.com/google/bloaty)
- `johnthagen/min-sized-rust` — [github.com/johnthagen/min-sized-rust](https://github.com/johnthagen/min-sized-rust)
- Module (Jan 2026) — [Rust vs. Zig in Embedded Systems (2026)](https://www.module.today/embedded-systems/rust-vs-zig-embedded-systems-borrow-checker-2026)
