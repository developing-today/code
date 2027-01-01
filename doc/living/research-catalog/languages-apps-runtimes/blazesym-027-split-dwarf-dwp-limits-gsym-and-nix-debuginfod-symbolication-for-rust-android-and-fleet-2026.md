# `blazesym` 0.2.7, Rust Split DWARF (`.dwo`/`.dwp`) Limits, Gsym, and Nix `separateDebugInfo` / `debuginfod` Symbolication for Rust, Android & Fleet (2026)

- **Status**: Living research catalog note (Lane 3 — Languages, Apps & Runtimes)
- **Last verified**: 2026-12-29
- **Refs**: `#20785`
- **Scope**: Pure-Rust address symbolization and reverse symbol inspection via **`blazesym` `0.2.0`–`0.2.7`** (`libbpf/blazesym`, `blazesym-c 0.1.11`), **Rust `-C split-debuginfo=unpacked|packed`** (`.dwo`/`.dwp` vs. `objcopy --only-keep-debug` + `.note.gnu.build-id`), **Gsym** & **Breakpad** off-device crash/profile pipelines, and **Nix `separateDebugInfo` / `debuginfod`** across Linux, macOS/Darwin, and Android for `developing-today/code`, `Id`, and `Fleet`.

## Executive Summary

Shipping small, stripped release binaries while preserving fast local link times and zero-overhead production crash/profile symbolication requires separating **dev-time link speed** from **production symbol distribution**:

1. **Pure-Rust symbolization with `blazesym` `0.2.7`** (released December 2026; BSD-3-Clause, MSRV `1.88.0`, 313 KiB, plus C API `blazesym-c 0.1.11` and Go bindings): Originally built inside Meta's **Strobelight** continuous profiler (handling billions of symbolization requests/day) and Quest VR crash backtrace pipelines, `blazesym` supports **ELF, DWARF, Gsym, Breakpad, Ksym, and BPF programs** behind pay-for-what-you-use feature flags, with first-class **off-device address normalization** and **reverse symbol inspection** (resolving file offsets for eBPF uprobe attachment) ([libbpf/blazesym](https://github.com/libbpf/blazesym); [blazesym v0.2 announcement](https://github.com/libbpf/blazesym/discussions/1318); [blazesym crates.io](https://crates.io/crates/blazesym/versions); [blazesym-c docs.rs](https://docs.rs/crate/blazesym-c/latest)).
2. **Why `-C split-debuginfo=unpacked` wins dev builds, while `.dwp` (`packed`) fails Linux production stripping**: Passing `-C split-debuginfo=unpacked` in Rust dev profiles (especially paired with `wild`, `lld`, or `mold`) cuts link time significantly by keeping DWARF out of linker relocations. Conversely, `-C split-debuginfo=packed` (`.dwp`) on Linux **does not** yield a clean stripped binary + standalone symbol artifact: the binary still embeds skeleton units and Rust `std` debuginfo, `.dwp` files lack an ELF build ID (breaking `debuginfod` lookup), and stripping the binary breaks `.dwp` resolution ([rust-lang/rust#105991](https://github.com/rust-lang/rust/issues/105991); [Rust Users Split-Debuginfo Thread](https://users.rust-lang.org/t/split-debuginfo-packed-produce-much-bigger-binary-than-expected/131473)).
3. **Production symbol pipeline (`build-id` + `separateDebugInfo` / Gsym)**: For Linux and Nix/R2 release artifacts, emit `.note.gnu.build-id`, split symbols post-link via `objcopy --only-keep-debug` + `--compress-debug-sections=zlib` (or `nixpkgs` `separateDebugInfo` served over `debuginfod`), and optionally compile DWARF into **Gsym** for orders-of-magnitude faster off-device symbolization in `blazesym` ([This Week in Package Management, Oct 2026](https://nesbitt.io/2026/10/10/this-week-in-package-management.html)).

## 1. Symbolization Format & Backend Matrix (`blazesym` 0.2.7)

| Format / Source               | Symbol Size | Source Line Info | Inlined Frames | Best Use Case in `developing-today/code`                                                                                                  |
| ----------------------------- | ----------- | ---------------- | -------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| **Gsym**                      | Yes         | Yes              | Yes            | Off-device `Fleet` / `Id` continuous profiling & crash symbolication (orders of magnitude faster and smaller than raw DWARF)              |
| **DWARF**                     | Yes         | Yes              | Yes            | Full interactive debugging (`gdb`/`lldb`) and Nix `separateDebugInfo` / `debuginfod` archives                                             |
| **Breakpad**                  | Yes         | Yes              | Yes            | Android NDK `.so` crash backtrace pipelines (human-readable text symbols; standard Android ecosystem format)                              |
| **ELF (`.symtab`/`.dynsym`)** | Yes         | No               | No             | Fallback function-name resolution on unstripped or mini-debuginfo binaries                                                                |
| **BPF Program**               | No          | Yes              | Yes            | Symbolizing eBPF programs alongside `aya` probes on `Fleet` Linux nodes                                                                   |
| **Ksym**                      | No          | No               | No             | Fast Linux kernel address resolution (note: `blazesym` does not yet use DWARF for kernel modules or support kernel address normalization) |

Sources: [libbpf/blazesym README](https://github.com/libbpf/blazesym), [blazesym v0.2 Discussion #1318](https://github.com/libbpf/blazesym/discussions/1318).

## 2. Design Trade-Offs, Failure Modes & Platform Caveats

- **Dev vs. Release Split-DWARF Trap**:
  - **Local dev (`Linux`)**: Set `split-debuginfo = "unpacked"` in local `.cargo/config.toml` (paired with `wild` or `rust-lld` and `debug = "line-tables-only"` or `"limited"`), avoiding linker DWARF relocation bottlenecks without hurting local `gdb`/`lldb`/`samply` runs.
  - **Release (`Linux`)**: Do **not** rely on `split-debuginfo = "packed"` (`.dwp`) for stripped production releases. Because `.dwp` files require the binary's skeleton DWARF units and carry no `.note.gnu.build-id`, they cannot be indexed by `debuginfod` and break if `strip = "debuginfo"` is enabled. Instead, build with `debug = "limited"` (or `"line-tables-only"`), embed `.note.gnu.build-id`, and separate symbols post-link via `objcopy --only-keep-debug` (or Nix `separateDebugInfo`), retaining an immutable build-ID-keyed symbol archive in R2/CI. (Rust `compiler-team#721` approved a future `-C split-debuginfo=post-link` flag for this workflow, tracked in [rust-lang/rust#105991](https://github.com/rust-lang/rust/issues/105991).)
- **macOS / Darwin Nix `separateDebugInfo` Caveat**: Unlike ELF linkers, macOS `ld64` leaves debug info in transient `.o` files referenced by a debug map that vanishes when Nix deletes `/private/tmp/nix-build-*` ([NixOS/nixpkgs#207816](https://github.com/NixOS/nixpkgs/issues/207816)). On Darwin Rust builds, use `-C split-debuginfo=packed` (which invokes `dsymutil` to emit a self-contained `.dSYM` bundle) rather than Linux-style `separateDebugInfo`.
- **`blazesym` OS & Kernel Boundaries**: `blazesym`'s primary target is **Linux** (full live process, kernel, and off-device address normalization). On **macOS and Windows**, `blazesym` supports file-based symbolization (`Breakpad`, `Elf`, `Gsym`) only—standalone address normalization and live process/kernel symbolization are not supported ([libbpf/blazesym](https://github.com/libbpf/blazesym)).
- **`elfutils` / `debuginfod` Security Hygiene**: Treat `debuginfod` / `eu-readelf` as untrusted-input parsers and keep `elfutils` patched against memory-safety bugs (e.g., `CVE-2025-1371` null-pointer dereference in `eu-readelf` `handle_dynamic_symtab` and buffer-overflow/DoS fixes in `SUSE-RU-2025:4092-1`; [OX CVE-2025-1371](https://www.ox.security/ox-radar/cve/CVE-2025-1371/); [SUSE-RU-2025:4092-1](https://www.suse.com/support/update/announcement/2025/suse-ru-20254092-1/)). Never point production hosts at untrusted public `DEBUGINFOD_URLS`.

## 3. Concrete Relevance to `developing-today/code`, `Id`, and `Fleet`

1. **Fast local Rust dev profile**: Pair `split-debuginfo = "unpacked"` with `wild` / `rust-lld` in developer profiles for `developing-today/code` while keeping release profiles on `.note.gnu.build-id` + post-link symbol separation (never `.dwp` + `strip`).
2. **Off-device `Fleet` & `Id` Android symbolization with `blazesym` `0.2.7`**: Normalize raw stack addresses on resource-constrained `Fleet` Linux nodes (and Android NDK `.so` crash dumps via Breakpad symbols) and symbolize off-device against R2-backed Gsym/DWARF/Breakpad artifacts—reusing `blazesym`'s `inspect` API to compute exact symbol offsets for `aya` eBPF uprobes.
3. **Hermetic Nix symbol parity**: Enable `separateDebugInfo = true` on Linux Nix derivations for `Fleet` services (backed by an internal `debuginfod` endpoint over Tailscale/LAN) and `-C split-debuginfo=packed` (`.dSYM`) for macOS developer artifacts.

## 4. Related Catalog Notes

- [Android NDK r30, API 37 & Build-ID Symbolication for `Id` Starter](./android-ndk-r30-api37-and-build-id-symbolication-for-id-starter.md)
- [`aya` 0.16: Pure-Rust eBPF, BTF CO-RE, Map Pinning & Type-Safe TC (2026)](./aya-016-pure-rust-ebpf-btf-core-map-pinning-and-type-safe-tc-2026.md)
- [`cargo-bloat`, `cargo-llvm-lines`, `twiggy`, `bloaty` & Min-Sized Rust (2026)](./cargo-bloat-012-cargo-llvm-lines-twiggy-bloaty-and-min-sized-rust-2025-2026-binary-size-and-monomorphization-profiling-for-id-roc-and-launchpad-2026.md)
- [`LIEF` 1.0.0: ELF/PE/Mach-O/Android DEX/OAT Rust Bindings vs. `patchelf` (2026)](./lief-100-2026-elf-pe-macho-android-dex-oat-rust-bindings-runtime-api-and-vs-patchelf-for-id-and-nix-2026.md)
- [`samply` & `bytehound` Rust CPU/Memory Profiling vs. `perf` (2026)](./samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md)
- [`Tracy` 0.13.1 & `rust-tracy-client` vs. Perfetto & `samply` (2026)](./tracy-0131-and-rust-tracy-client-tracing-tracy-feature-flags-security-boundaries-vs-perfetto-and-samply-2026.md)
- [`wild` Linker & `libwild` (2025–2026) vs. `mold` & `lld`](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)
