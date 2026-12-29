# Zig `0.18-dev` (Oct–Dec 2026): Russ Cox `fp` Float Formatting/Parsing, Partial Operator Precedence, Package Conflict Management & Naked Package Metadata for Roc, `id`, and Nix

- **Slug**: `zig-018-dev-late-2026-fp-float-formatting-partial-precedence-package-conflicts-and-naked-package-paths-for-roc-and-id-2026`
- **Category**: Systems Languages, Compiler & Build-System Tooling, Performance Engineering
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Verified**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Tracking**: `Refs #20785`
- **Primary Upstream**: [Zig 2026 Devlog](https://ziglang.org/devlog/2026/), [Zig News](https://ziglang.org/news/) (latest stable **`0.17.1`**, Nov 3, 2026; `master` branch targeting **`0.18`** through Dec 24, 2026)

## 1. Executive Summary

Following the `0.17.0` (Oct 2, 2026) and `0.17.1` (Nov 3, 2026) stable releases, Zig's `master` branch (`0.18-dev`) landed five high-impact language, standard-library, and package-manager changes between **October 13 and December 24, 2026** ([Zig 2026 Devlog](https://ziglang.org/devlog/2026/)). Because Roc's rewritten compiler (`roc 0.1.0`), `libghostty-vt`, and cross-compiled C/Rust build pipelines (`cargo-zigbuild`) all sit directly on Zig's toolchain and build system, these changes shape both performance and upgrade ergonomics for `developing-today/code`:

1. **New `fp` Floating-Point Engine (`Dec 24, 2026`)**: Replaces `ryu` (formatting) and `eisel-lemire` (parsing) in `std` with an algorithm based on Russ Cox's `fp` series, cutting `f64` formatting time in half (**`28.64 ns` → `14.49 ns`**), trimming binary size by **~50–65%**, and speeding up `f128` parsing by **~9,274x** (**`1,117,267.61 ns` → `120.47 ns`**).
2. **Package Conflict Management & Package Instances (`Dec 4, 2026`)**: Upgrades `build.zig.zon` dependency resolution to detect multi-version fingerprint collisions as hard errors with explicit maintainer resolutions (**Selection** vs. **Namespacing/Exemption**) and canonical option sharing across **Package Instances**.
3. **Naked Package Metadata, Hash Consistency Validation & `--print-tree` (`Oct 13–20, 2026`)**: Allows third-party non-Zig archives (no `build.zig.zon`) to declare `.version` and `.paths` filters next to `.url`—shrinking `zlib` from **`4.3 MiB` to `1.2 MiB`** and eliminating brittle `N-V-...` hashes—while rejecting contradictory hashes for identical fingerprint+semver pairs.
4. **Partial Operator Precedence (`Oct 24, 2026`, issue `#114`) & Permissive Assignment Grammar (`Dec 21, 2026`, PR `#37535`)**: Eliminates ambiguous operator combinations (e.g., `x orelse y == z`) via compile errors with a one-cycle `zig fmt --upgrade` migration helper, while allowing single assignments inside nested `if`/`for`/`while`/`defer` bodies after formal-grammar fuzzing (`#36094`).

## 2. Standard Library Breakthrough: `fp` Float Formatting & Parsing (Dec 24, 2026)

Marc Tiehuis upstreamed a new floating-point parsing and formatting implementation (`fp`, based on Russ Cox's articles) into Zig's `std`, replacing `ryu` and `eisel-lemire` ([Zig 2026 Devlog](https://ziglang.org/devlog/2026/)).

| Metric (`zig build perf -Doptimize=ReleaseFast`, upstream devlog) | Previous `std` (`ryu` / `eisel-lemire`) | New `fp` Implementation | Observed Delta                                   |
| :---------------------------------------------------------------- | :-------------------------------------- | :---------------------- | :----------------------------------------------- |
| **`f64` scientific format** (`--seed=0 --zmij=true`, 10k iters)   | `28.64 ns`                              | `14.49 ns`              | **~2.0x faster**                                 |
| **`f64` scientific parse**                                        | `19.09 ns`                              | `16.50 ns`              | **~14% faster**                                  |
| **`f128` scientific format** (1,000 samples)                      | `220.73 ns`                             | `149.48 ns`             | **~1.48x faster**                                |
| **`f128` scientific parse** (1,000 samples)                       | `1,117,267.61 ns`                       | `120.47 ns`             | **~9,274x faster** (avoids slow bigint fallback) |
| **Code size (`small` mode)**                                      | `30.4 KiB`                              | `10.6 KiB`              | **-65.1%**                                       |
| **Code size (`fast` mode)**                                       | `45.4 KiB`                              | `23.2 KiB`              | **-48.9%**                                       |
| **Extended-type (`> f64`) lookup tables**                         | `~320 KiB` (naive)                      | `8.9 KiB` (compacted)   | **-97.2%**                                       |

### Behavioral & Correctness Details

- **Arbitrary Requested Precision**: `std.debug.format("{d.50}
", .{@as(f64, 123.1)})` now outputs exact digits (`123.09999999999999431565811391919851303100585937500000`) instead of trailing-zero truncation (`123.100000...`).
- **Allocation-Free Midpoint Fallback & Improved Rounding**: Handles ambiguous midpoint cases without dynamic memory allocation and corrects edge-case rounding deviations that previously remained round-trippable but non-canonical.
- **Wasm & Embedded Impact**: Cutting `small`-mode float formatting/parsing from `30.4 KiB` to `10.6 KiB` directly shrinks Zig-compiled Wasm modules (such as Roc Wasm builds, `libghostty-vt` Wasm, and Android native `.so` binaries). Note: exact snapshot tests comparing formatted high-precision floats against `0.17.x` output may see diffs on edge-case precisions.

## 3. Language & Grammar Changes (`#114` & `#37535`)

### Partial Operator Precedence (Oct 24, 2026)

After ten years, Zig implemented issue `#114` (by CMDRZero, with grammar work by Isaac Freund): operators without an unambiguous, non-surprising precedence relationship now trigger a compile error requiring explicit parentheses ([Zig 2026 Devlog](https://ziglang.org/devlog/2026/)).

- **Retained Unambiguous Arithmetic/Comparison Chain**: `* / *% *| %` > `+ - +% -% +| -|` > `== != < > <= >=` > `and` > `or` (while mixing `%` with `*`/`/` or chaining `%` requires parentheses).
- **Newly Rejected Ambiguities**: Expressions like `x orelse y == z` now fail with `error: ambiguous operator precedence` and a note showing the `0.17.x` grouping (`(... orelse ...) == ...`).
- **Real-World Churn**: Across Zig's own 1M+ LOC codebase, only **353 lines** needed changes.
- **Migration Tooling**: `zig fmt --upgrade` automatically inserts parentheses preserving `0.17.x` evaluation order (the `--upgrade` flag will be removed after one release cycle). Upstream recommends reviewing diffs—especially `a orelse b() catch c`, where `0.17.x` parsed `(a orelse b()) catch c` even when `a orelse (b() catch c)` was often intended.

### More Permissive Assignment Expression Grammar (Dec 21, 2026)

Following compiler-vs-formal-grammar fuzzing (`#36094`), PR `#37535` (Isaac Freund) permits single assignment expressions inside nested `if`, `for`, `while`, and `defer` bodies—for example:

```zig
for (0..42) |_| if (x > 42) x -= 1;
defer if (x != 42) x = 42;
```

Destructuring / multiple assignments remain disallowed in those contexts.

## 4. Package Manager & Build System Hardening (Oct–Dec 2026)

Building on `0.17.0`'s maker/configurer process split (`zig build -h` down from `150 ms` to `14.3 ms`) and compiler-to-maker package-management extraction, `0.18-dev` closes four major dependency-graph pain points ([Zig 2026 Devlog](https://ziglang.org/devlog/2026/)):

| Feature (Date)                                                        | Mechanism                                                                                                                                                                                                                      | Practical Impact for Zig/C/Nix Builds                                                                                                                                            |
| :-------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`zig build --print-tree`, `--configure`, `--fetch`** (Oct 13, 2026) | Prints the colorized dependency tree before configurer runs; separates `--configure` (exit post-configuration) from `--fetch` (fetch all including lazy deps without configuring)                                              | Lets CI and Nix fetchers pre-populate offline dependency trees and debug broken configurers without executing `build.zig`                                                        |
| **Package Hash Consistency Validation** (Oct 14, 2026)                | Fails the build if two nodes share a `fingerprint` and equal semantic version but carry different content hashes                                                                                                               | Immediately surfaces unbumped releases, unreleased branch pins, or fork ownership disputes (`hint: use --print-tree`)                                                            |
| **Naked Package Metadata (`.version`, `.paths`)** (Oct 20, 2026)      | Opt-in `.version` and `.paths` filters directly in `build.zig.zon` for third-party C/C++ tarballs lacking a `build.zig.zon`                                                                                                    | Replaces brittle `N-V-...` hashes with readable `zlib-1.3.2-...` hashes, strips OS-hostile symlinks/hidden files, and shrinks fetched trees (e.g., `zlib` `4.3 MiB` → `1.2 MiB`) |
| **Package Conflict Management & Package Instances** (Dec 4, 2026)     | Multi-version collisions on the same fingerprint become explicit errors resolved via **Selection** (single canonical version) or **Namespacing/Exemption** (coexistence); handles repeated builds with differing build options | Prevents silent diamond-dependency bloat and mismatched C ABI options when transitive dependencies share a C library                                                             |

## 5. Companion Context: `std.ArrayList.lockPointers()`, `zig libc` & Windows Native API

Three earlier 2026 `devlog` pillars reinforce why Zig `0.17`–`0.18` matters for ABI and systems reliability in `developing-today/code`:

- **Pointer-Stability Locks on `std.ArrayList` (Aug 27, 2026)**: Calling `list.lockPointers()` / `unlockPointers()` catches dangling slice/pointer bugs across reallocations _and_ in-place shifts (`orderedRemove()`, `pop()`) via debug assertions.
- **`zig libc` ZCU Sharing (Jan 31, 2026)**: Replaces ~250 vendored C files (with ~2,032 remaining) with Zig wrappers compiled inside the same Zig Compilation Unit (ZCU) as application code, enabling frontend cross-boundary optimization (LTO-like inlining across `libc`) and smaller static binaries.
- **Windows `ntdll` Native API Policy (Feb 3, 2026)**: Bypasses `kernel32.dll` / `advapi32.dll` (`SystemFunction036` → `bcryptprimitives.dll` load/heap-alloc failures under load) in favor of `ntdll` (`\Device\CNG`, `NtReadFile` with APC cancellation), eliminating nondeterministic first-RNG latencies and heap allocations on Windows.

## 6. Concrete Relevance & Action Plan for `developing-today/code`

1. **Roc Zig Compiler & Platforms (`roc-arcade-program`, `id`)**:
   - Expect `fp` float formatting (`Dec 24`) to shrink Roc Wasm/native runtime overhead and accelerate high-precision float formatting, but audit any Roc platform or host snapshot tests asserting exact high-precision decimal strings when moving from Zig `0.17.1` to `0.18`.
   - Plan a clean, reviewed pass with `zig fmt --upgrade` (not blind auto-apply) on Zig host/platform code to catch latent `orelse`/`catch` precedence bugs once `0.18` tags.
2. **Hermetic C/C++ Dependencies & Nix Caching**:
   - Adopt naked-package `.version` + `.paths` allowlists for vendored C libraries (`zlib`, `OpenBLAS`, audio/codec deps) in any `build.zig.zon`, cutting archive sizes (`~70%` in the `zlib` example) and avoiding macOS/Windows symlink extraction failures.
   - Use `zig build --fetch` + `--print-tree` in Nix fixed-output derivations to pre-fetch lazy dependencies cleanly without running `configurer`.
3. **Memory-Safety Hygiene in Zig Hosts**: Use `std.ArrayList.lockPointers()` in parser/arena/host-buffer code (e.g., Roc host string/record staging buffers) during `zig test` to catch pointer-invalidation bugs immediately in CI.

## 7. Related Research Catalog Entries

- [`zig-0170-and-0171-breaking-migration-abi-soundness-build-server-protocol-and-uring-regression-audit-2026.md`](./zig-0170-and-0171-breaking-migration-abi-soundness-build-server-protocol-and-uring-regression-audit-2026.md)
- [`zig-016-to-017-dev-2026-refresh-self-hosted-x86-64-backend-30ms-elf-linker-14ms-build-system-and-addtranslatec-2026.md`](./zig-016-to-017-dev-2026-refresh-self-hosted-x86-64-backend-30ms-elf-linker-14ms-build-system-and-addtranslatec-2026.md)
- [`roc-010-official-release-zig-compiler-wasm-modules-and-benchmarks-2026.md`](./roc-010-official-release-zig-compiler-wasm-modules-and-benchmarks-2026.md)
- [`roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md`](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md)
- [`libghostty-vt-10-nov-2026-zig-017-stable-c-abi-opaque-handles-simd128-wasm-and-feature-stripping-2026.md`](./libghostty-vt-10-nov-2026-zig-017-stable-c-abi-opaque-handles-simd128-wasm-and-feature-stripping-2026.md)
- [`cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md`](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)
