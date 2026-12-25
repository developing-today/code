# Rust 1.101.0 (December 2026) Release Audit: Stabilizations, ABI Guarantees, Cargo `trim-paths`, and Migration for `id`, `fleet`, and `roc`

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Status**: Living Research Entry (Audited 2026-12-25)
- **Target Release**: Rust `1.101.0` (released December 24, 2026)
- **Primary Sources**:
  - [Announcing Rust 1.101.0 — Rust Blog (2026-12-24)](https://blog.rust-lang.org/2026/12/24/Rust-1.101.0/)
  - [Rust `RELEASES.md` (`rust-lang/rust`)](https://github.com/rust-lang/rust/blob/main/RELEASES.md)
  - [Rust 1.101: Cargo `trim-paths`, `#[optimize]`, and Git CLI — Promptea](https://www.promptea.me/en/blog/rust-1-101-cargo-trim-paths-optimize-attribute-git-cli)
  - [Rust 1.101 Release Notes Digest — Xerj](https://xerj.org/science/rust-1-101-release-notes)
- **Related Research**:
  - [Rust 1.100.0 & 1.100.1 Migration Audit](./rust-1100-and-11001-never-type-allocator-api-dropguard-cargo-min-publish-age-and-build-dir-migration-2026.md)
  - [WASI 0.3.3 Cooperative Threading, `wasi:http/filter`, and Rust 1.100 Tier 2 `wasm32-wasip3`](./wasi-033-cooperative-threading-http-filter-world-and-rust-1100-tier2-wasm32-wasip3-2026.md)
  - [rustc 2026 Compiler Speedups, 64B AST Nodes, `rustc_codegen_gcc`, and Cranelift Backends](./rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026.md)
  - [Tracy 0.13.1 & `tracy-client` Security Boundaries vs. Perfetto and `samply`](./tracy-0131-and-rust-tracy-client-tracing-tracy-feature-flags-security-boundaries-vs-perfetto-and-samply-2026.md)
  - [Wild Linker & `rustc_codegen_cranelift` vs. `lld`/`mold` Dev Cycles](./wild-linker-and-rustc-codegen-cranelift-vs-lld-mold-rust-dev-cycles-2026.md)

---

## Executive Summary

Rust `1.101.0` (December 24, 2026) ships immediately after the `1.100.0` / `1.100.1` cycle and delivers a high-impact set of ABI, build-hygiene, concurrency, and WebAssembly stabilizations directly relevant to `developing-today/code` (`id`, `fleet`, `roc` hosts, and Nix-managed builds):

1. **Mutual ABI Compatibility Between `extern "C"` and `extern "C-unwind"`**: Rust now formally guarantees that `extern "C"` and `extern "C-unwind"` functions are mutually ABI-compatible, and implements `Fn` traits for safe functions of _any_ ABI. This removes a long-standing FFI footgun for C/Zig/Roc dynamic library boundaries and plugin hosts.
2. **Cargo `trim-paths` (RFC 3127)**: `[profile.release] trim-paths = "object"` is stable, stripping absolute local paths (usernames, `$HOME`, build roots) from binaries, panic messages, and debuginfo—improving both privacy and reproducible Nix/CI builds, though requiring verification against `samply`, Perfetto, and DWARF symbolication pipelines.
3. **Configurable Default Cargo Profiles & Git CLI Default**: Cargo adds `build.profile` and `install.profile` (preparing for a future where `dev` emits less debuginfo by default) and switches git dependency fetching to use the system `git` CLI when present (with an upcoming plan to _require_ `git`, and a temporary escape hatch `net.git-fetch-with-cli = false` that matters for hermetic Nix sandboxes).
4. **Per-Function Optimization Hints (`#[optimize(size|speed|none)]`) & WebAssembly `wide-arithmetic`**: Fine-grained codegen hints (also inherited by nested closures) pair with stabilized WebAssembly `wide-arithmetic` and `-Cembed-metadata` to trim Wasm/binary footprints and speed up hot loops without sacrificing workspace-wide profile simplicity.
5. **Zero-Cost Thread-Safe Sharing via `std::sync::SyncView<T>` & Low-Level Pointer/Bit-Twiddling APIs**: `SyncView<T>` lets structs holding non-`Sync` interior-mutable fields (such as `mpsc::Receiver<T>`) be shared (`&T`) across threads with compile-time `&mut` gating and zero atomic/mutex overhead, alongside aligned pointer casts (`try_cast_aligned`, `cast_slice`), funnel shifts (`funnel_shl`/`funnel_shr`), and `CStr::display`.

---

## Key Stabilizations & Technical Deep Dive

### 1. Language & ABI Guarantees

| Feature                                                | Summary                                                                                                                                                                   | Practical Impact                                                                                                                                                                                                              |
| :----------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`extern "C"` <-> `extern "C-unwind"` ABI guarantee** | Formalizes mutual ABI compatibility between `extern "C"` and `extern "C-unwind"` function pointers/definitions.                                                           | Eliminates UB concerns when transmuting or registering callbacks across C, Zig, and Roc dynamic libraries (`cdylib`/DLL) where one side unwinds and the other uses plain C ABI.                                               |
| **`Fn` traits for safe functions of any ABI**          | Safe `fn` items/pointers with non-Rust ABIs (e.g., `extern "C" fn(...)`) now implement `Fn`, `FnMut`, and `FnOnce`.                                                       | Simplifies generic host registration and callback combinators in `roc` hosts and FFI bridges without wrapper closures.                                                                                                        |
| **`#[optimize(size\|speed\|none)]`**                   | Per-function compiler optimization hints; effective only on optimized builds (no-op at `-C opt-level=0`). Also applies to closures defined inside the annotated function. | Lets `id` and `roc-arcade` mark cold CLI/error paths `#[optimize(size)]` while keeping inner rendering/DSP/crypto loops `#[optimize(speed)]`—or selectively disabling optimization with `#[optimize(none)]` during debugging. |
| **Deferred unary operand inference**                   | Unary operators (`-`, `!`, `*`) can defer operand type inference until more context is available.                                                                         | Reduces spurious type annotations in generic numeric and bit-manipulation code.                                                                                                                                               |
| **Associated type paths in type parameter defaults**   | Fixes resolution of associated type paths inside default type parameters.                                                                                                 | Unblocks cleaner trait-parameterized abstractions in shared crates.                                                                                                                                                           |
| **`let_underscore_drop_guard` lint**                   | Warns on `let _ = guard;` where a `DropGuard` (stabilized in Rust `1.100.0`) would be dropped immediately instead of held to scope exit.                                  | Directly protects against silent scope-guard bugs introduced when migrating to `std::mem::DropGuard` from `1.100.0`.                                                                                                          |

### 2. Cargo & Compiler Workflow Changes

#### `trim-paths = "object"` (RFC 3127)

```toml
[profile.release]
trim-paths = "object"
```

- **What it does**: Remaps/strips absolute source, sysroot, and dependency paths from compiled object files, panic strings, and debuginfo.
- **Why it matters**: Prevents leaking developer home directories into release artifacts and increases bit-for-bit reproducibility across workstations, CI runners, and Nix derivations. The Cargo team has also signaled it is considering making `"object"` the default for some built-in profiles in a future release.
- **Caveat / Failure Mode**: Stripping absolute paths can break local source-file resolution in debuggers (`gdb`/`lldb`), profilers (`samply`, Perfetto, Tracy symbolication), crash reporters, and coverage tools unless source-map prefixes are configured. Keep `trim-paths` scoped to `release` / `dist` profiles first, and validate symbolication against the profiling workflows documented in the [Tracy/Perfetto/`samply` audit](./tracy-0131-and-rust-tracy-client-tracing-tracy-feature-flags-security-boundaries-vs-perfetto-and-samply-2026.md).

#### Configurable Default Profiles (`build.profile`, `install.profile`)

```toml
# .cargo/config.toml
[build]
profile = "debug"

[install]
profile = "release"
```

- **Why it matters**: The Rust team is actively exploring making the default `dev` profile faster by emitting less debuginfo out of the box. Workspaces or developer machines that depend on full DWARF symbols in `dev` builds can pin `build.profile = "debug"` now to insulate against future default changes, complementing Cranelift + Wild fast-iteration setups covered in the [Wild linker & Cranelift study](./wild-linker-and-rustc-codegen-cranelift-vs-lld-mold-rust-dev-cycles-2026.md).

#### Cargo Git CLI Default & Hermetic Nix Sandboxes

- **Behavior change**: Cargo now shells out to the system `git` CLI to fetch git dependencies whenever `git` is installed on `PATH`, falling back to its built-in `libgit2` implementation only when `git` is absent.
- **Rationale**: Respects user SSH configs, credential helpers, and modern git auth out of the box. Cargo plans to **require** the `git` CLI in a future release.
- **Nix / CI Failure Mode**: In minimal containers or Nix sandboxes where `git` is present with a restricted `HOME` or custom `GIT_CONFIG_*` environment, unexpected SSH/proxy/safe-directory errors can surface if a build touches git dependencies (rather than vendored Cargo lockfiles).
  - **Immediate mitigation**: Verify all Nix derivations use vendored sources (`cargoLock` / `fetchCargoVendor`); if a non-hermetic dev shell or CI job regresses, use the temporary escape hatch `net.git-fetch-with-cli = false` while fixing the `git` environment—knowing this escape hatch will eventually be removed.

#### Compiler Flags & WebAssembly Target Features

- **`-Cembed-metadata`**: Stabilizes `-Zembed-metadata`. Setting `-Cembed-metadata=no` on intermediate crates where metadata is already emitted in `.rmeta` reduces `.rlib` disk footprint and I/O in large multi-crate workspaces (especially when paired with the `rustc` 2026 frontend/codegen speedups in the [rustc 2026 speedups audit](./rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026.md)).
- **WebAssembly `wide-arithmetic` target feature**: Stabilizes the Wasm `wide-arithmetic` feature (`-C target-feature=+wide-arithmetic`), enabling native 128-bit integer add/sub/mul instructions (`i64.add128`, `i64.sub128`, `i64.mul_wide_*`) on runtimes that support the proposal. High leverage for cryptographic primitives (e.g., BLAKE3/Ed25519/Curve25519), fixed-point math, and 64-bit-wide emulation loops in Wasm components targeting `wasm32-wasip2` / `wasm32-wasip3` (see [WASI 0.3.3 & Rust `wasm32-wasip3`](./wasi-033-cooperative-threading-http-filter-world-and-rust-1100-tier2-wasm32-wasip3-2026.md)).

### 3. Standard Library Stabilizations Worth Adopting

- **`std::sync::SyncView<T>`**:
  - Wraps a non-`Sync` value `T` (e.g., `mpsc::Receiver<u32>`, `Cell<T>`, `RefCell<T>`) inside a `Sync` wrapper with **zero runtime cost** (no `Mutex`, no atomics).
  - Shared `&SyncView<T>` references cannot access the inner `T`; only unique `&mut SyncView<T>` access (proven at compile time) exposes `&mut T`.
  - **Use case**: Allows an enclosing `struct` containing mostly read-only shared state plus one non-`Sync` control handle/receiver to implement `Sync` cleanly for `Arc<State>` sharing across worker threads, without wrapping the single-owner field in a spurious `Mutex`.
- **Pointer Alignment & Slice Casting**:
  - `<*const T>::try_cast_aligned`, `<*mut T>::try_cast_aligned`, `NonNull::try_cast_aligned`
  - `<*const T>::cast_slice`, `<*mut T>::cast_slice`, `NonNull::cast_slice`
  - Replaces error-prone manual `align_offset` / `slice::from_raw_parts` boilerplate in zero-copy decoders, FFI buffers, and Roc/Zig memory-layout bridges.
- **Funnel Shifts**:
  - `<uN>::funnel_shl`, `<uN>::funnel_shr`, `<uN>::unchecked_funnel_shl`, `<uN>::unchecked_funnel_shr`
  - Maps directly to single-cycle CPU funnel-shift / double-precision shift instructions (`SHLD`/`SHRD`, `EXTR`), useful in bitstream parsers, hash functions, and retro-console/arcade emulators.
- **Strings, Slices, `NonZero`, `CStr`, and Custom `Debug` Builders**:
  - `String::into_chars` (`string::IntoChars`) — owned `char` iterator without cloning or keeping a `String` borrow alive.
  - `Vec::try_remove` — bounds-checked non-panicking removal (`Option<T>`).
  - `vec::IntoIter` explicitly nameable with custom allocators + `vec::IntoIter::allocator` (extends the `1.100.0` `Allocator` stabilization).
  - `<[T]>::split_once` / `<[T]>::rsplit_once` — brings `str::split_once` ergonomics to arbitrary byte/element slices (protocol framing, line/delimiter parsing).
  - `From<&NonZero<T>> for &T`, `From<[NonZero<T>; N]> for [T; N]`, and `TryFrom` conversions for `&NonZero<T>`, `&[NonZero<T>]`, and `[NonZero<T>; N]`.
  - `ffi::CStr::display` (`ffi::c_str::Display`) — ergonomic lossy UTF-8 formatting for C strings across FFI logs without allocating via `to_string_lossy()`.
  - `fmt::Debug{List,Map,Set,Struct,Tuple}::*_with` — closure-based formatting without temporary wrapper structs.
  - `impl Default for NumBuffer`.
  - **Windows & LoongArch**: `os::windows::process::CommandExt::inherit_handles`, `os::windows::process::ExitCodeExt`, `arch::loongarch64::{lsx_*, lasx_*}`.
  - **`const` contexts**: `len` and `is_empty` stabilized on `BinaryHeap`, `BTreeMap`, `BTreeSet`, `LinkedList`, and `VecDeque`.

### 4. Deprecations & Compatibility Notes

- **`std::vec::from_elem` deprecated**: Accidentally stabilized in Rust `1.0`; replace any legacy occurrences with `vec![elem; n]`.
- **`let_underscore_drop_guard`**: New lint may fire in crates that adopted `std::mem::DropGuard` in `1.100.0` and accidentally wrote `let _ = ...` instead of `let _guard = ...`.

---

## Migration & Impact Matrix for `developing-today/code`

| Subsystem                                             | Actionable Upgrade / Check                                                                                                                                                                                                                 | Priority   | Risk / Watchout                                                                                                                           |
| :---------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------- | :---------------------------------------------------------------------------------------------------------------------------------------- |
| **Workspace Toolchain (`rust-toolchain.toml` / Nix)** | Bump target toolchain from `1.100.1` -> `1.101.0` after CI smoke test; run `cargo clippy` to catch `let_underscore_drop_guard` and `vec::from_elem`.                                                                                       | High       | Low; check Nix `fetchCargoVendor` so Cargo's new `git` CLI default never triggers network fetches in sandboxed builds.                    |
| **`id` & `fleet` Release Profiles**                   | Pilot `[profile.release] trim-paths = "object"` for reproducible, path-sanitized release artifacts.                                                                                                                                        | High       | Medium; verify `samply`, Perfetto, and panic stack traces still resolve source lines in local/staging profiling before enabling globally. |
| **FFI / Roc Hosts / DLL Boundaries**                  | Remove redundant wrapper closures around `extern "C"` callbacks (now `Fn`-compatible) and audit `extern "C"` vs. `extern "C-unwind"` boundary signatures using the new mutual ABI guarantee; adopt `CStr::display` and `try_cast_aligned`. | Medium     | Low; ensure any crossing that actually unwinds still declares `extern "C-unwind"` on the unwinding side.                                  |
| **Wasm / `roc-arcade` / Component Targets**           | Benchmark `#[optimize(size)]` on cold error/CLI paths and `#[optimize(speed)]` on hot loops; gate `-C target-feature=+wide-arithmetic` behind runtime capability checks (Wasmtime / browser engines).                                      | Medium     | Medium; `wide-arithmetic` requires runtime support—do not enable unconditionally for legacy browser Wasm builds.                          |
| **Concurrency (`id` / `fleet` Workers)**              | Replace single-owner `Mutex<mpsc::Receiver<_>>` or similar non-`Sync` interior-mutable fields inside `Arc<T>` structs with `std::sync::SyncView<T>` where only `&mut` init/teardown touches the inner field.                               | Low–Medium | Low; compile-time checked with zero runtime overhead.                                                                                     |
| **Large Workspace Disk / CI Cache**                   | Evaluate `-Cembed-metadata=no` on intermediate library crates in CI to shrink `.rlib` cache footprint.                                                                                                                                     | Low        | Low; confirm downstream proc-macro and `rust-analyzer` tooling behavior before making default.                                            |

---

## Adjacent Ecosystem Signals to Track Next

Two late-December 2026 signals surfaced alongside the `1.101.0` release and warrant dedicated follow-up audits in Lane 3:

1. **Browser Wasm Component Targets (`wasm32-webp2` & `wasm32-none-component`)**:
   - [`rust-lang/compiler-team#1037`](https://github.com/rust-lang/compiler-team/issues/1037) proposes a Tier 3 `wasm32-webp2` target (`target_os = "web"`, `target_env = "p2"`, `wasi-libc` targeting `web.wit`), while `wasm32-none-component` has begun appearing in `rustup-components-history`. Relevant to `id` browser plugins and `roc-arcade` web hosts.
2. **Zero-Copy IPC & Rust-on-GPU Performance Engineering**:
   - `iceoryx2 0.11` (December 23, 2026: network communication, gateways, and simulation clock) and VectorWare's Rust-on-GPU benchmark ("Beating optimized CUDA by 18% with ordinary Rust", December 23, 2026) represent concrete performance-engineering milestones for Rust systems and compute runtimes.
