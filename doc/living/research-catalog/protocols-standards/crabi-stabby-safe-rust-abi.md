---
slug: crabi-stabby-safe-rust-abi
title: "crABI, stabby, and abi_stable: Safe-Language Stable ABI Designs for Dynamic Plugins"
category: protocols-standards
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-28"
next_refresh_at: "2027-03-01"
related_items:
  - ../software-tools/rust-zig-roc-stable-abi-dll-boundaries.md
  - wasi-preview2-component-model.md
---

# `crABI`, `stabby`, and `abi_stable`: Safe-Language Stable ABI Designs for Dynamic Plugins

## 1. Overview & Motivation

Rust intentionally leaves `extern "Rust"` unstable so `rustc` can freely reorder struct fields, pack enum niches, and evolve calling conventions across compiler releases. While that freedom maximizes static optimization, it breaks native dynamic linking (`dlopen` / `LoadLibrary`) whenever a host binary and a plugin `.so`/`.dylib`/`.dll` are compiled separately or with different `rustc` versions.

Three distinct approaches address this gap—complementing the broader native boundary analysis in [DLL Dynamic Linking & Stable ABI Boundaries](../software-tools/rust-zig-roc-stable-abi-dll-boundaries.md) and the sandboxed alternative in [WASI Preview 2 Component Model](wasi-preview2-component-model.md):

1. **`stabby` (ZettaScale Labs):** A production crate encoding deterministic, niche-optimized ABI layouts and cross-FFI allocator contracts purely in Rust's type system (`IStable`).
2. **`abi_stable`:** A mature Rust-to-Rust FFI crate centered on load-time runtime layout reflection (`#[derive(StableAbi)]`), FFI-safe trait objects (`#[sabi_trait]`), and minor-version-extensible `Prefix` vtables.
3. **`crABI` (Mara Bos & Jonathan Dönszelman):** A compiler/language-level research track exploring an opt-in safe-language ABI richer than C (slices, niche-aware enums, explicit ownership) without freezing `extern "Rust"`.

## 2. Architecture, Mechanics & Layout Models

| Dimension                     | `stabby`                                                                                                                        | `abi_stable`                                                                                        | `crABI` (Research Track)                                                                       |
| :---------------------------- | :------------------------------------------------------------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------- |
| **Maturity**                  | Production crate (actively maintained, MIRI-tested)                                                                             | Mature production crate                                                                             | Design/research exploration (not stabilized in `rustc`)                                        |
| **Layout Verification**       | Compile-time type-level `IStable` layout/niche encoding + optional `<fn>_stabbied(&TypeReport)` runtime check & linker canaries | Runtime layout reflection at `dlopen` load time via `#[derive(StableAbi)]` and `RootModule`         | Compiler-enforced calling convention & layout rules (`extern "crabi"` / `repr(crabi)` concept) |
| **Enum & Niche Optimization** | Compact niche-optimized `repr(stabby)` enums via associated types (without `generic_const_exprs`)                               | Fatter tagged unions (`#[repr(C)]` / `#[repr(u8)]`), no cross-FFI niche packing                     | Aims to standardize niche/tagged-union layout across safe languages                            |
| **Trait Objects & Async**     | Single- and multi-trait `DynRef`/`DynMut`/`DynBox` + FFI-safe `Future` & closures                                               | `#[sabi_trait]` single-trait objects, `NonExhaustive` enums; limited closure/async `Future` support | Language-level ownership & fat-pointer conventions (design goal)                               |
| **Allocator & Ownership**     | `RustAlloc` default cross-FFI `GlobalAlloc` vtable + shared `AllocPrefix` enabling zero-realloc `Vec`/`Arc`/`Box` conversions   | `RBox`, `RVec`, `RString`, `RArc` carrying allocator vtables                                        | Explicit ownership transfer semantics across FFI boundaries                                    |
| **Dynamic Unloading**         | Supported with care (caller must ensure no dangling vtable/type refs)                                                           | Explicitly **no dynamic library unloading** (designed for startup-loaded plugins)                   | Depends on future runtime/linker contract                                                      |

### Key Technical Mechanisms

- **`stabby`'s Type-Level Layout & Safety Gates:**
  - `#[stabby::stabby]` derives `IStable`, encoding size, alignment, and unused bit patterns (niches) into associated types so `Option<T>`, `Result<T, E>`, and multi-variant enums remain compact across FFI without needing nightly `generic_const_exprs`.
  - For non-generic structs, `#[stabby::stabby]` enforces optimal `repr(C)` field ordering at compile time so users do not accidentally introduce silent padding bloat.
  - `#[stabby::export]` emits a companion `<fn>_stabbied(&TypeReport)` symbol that lets hosts verify full type-layout equality before invoking a plugin symbol; `#[stabby::export(canaries)]` additionally embeds linker-enforced canaries checking `rustc` version, `opt_level`, and target triple when strict build matching is desired.
  - `RustAlloc` provides a default cross-FFI `GlobalAlloc` vtable with a shared `AllocPrefix`, enabling `wasm32` compatibility and zero-reallocation conversions between standard `Vec`/`Box`/`Arc` and their FFI-safe counterparts.
- **`abi_stable`'s Load-Time Reflection & Evolution:**
  - `#[derive(StableAbi)]` builds a recursive `TypeLayout` descriptor checked once when the host loads a `RootModule`, rejecting mismatched field types, sizes, or alignments with a structured diagnostic instead of UB.
  - `Prefix` types allow hosts and plugins to evolve vtables and module exports across minor semver bumps by appending new fields while remaining binary-compatible with older callers.
  - `#[sabi_extern_fn]` wraps exported functions in an abort-on-unwind guard so Rust panics never unwind across the FFI boundary.
- **`crABI`'s Compiler-Level Scope:**
  - Rather than forcing Rust to freeze `extern "Rust"`, `crABI` explores an opt-in ABI sitting between `extern "C"` and `extern "Rust"` that preserves high-level invariants (fat pointers/slices, `Result`/`Option` niches, ownership) across compiler versions and potentially across other memory-safe languages.

## 3. Trade-Offs, Failure Modes & Version Skew

### Performance & Ergonomics Trade-Offs

- **`stabby` Enum Ergonomics:** `repr(stabby)` enums cannot use native Rust `match` syntax directly (requiring `.match_ref(...)` / visitor methods) and can run slightly slower than standard `rustc` enums on CPU-bound hot loops because niche discrimination relies on non-`const` logic—though they can win on memory-bandwidth-bound workloads due to smaller footprint.
- **`abi_stable` Binary Size & Unload Ban:** `abi_stable`'s runtime reflection metadata increases binary size and compile time, and its deliberate refusal to support `dlclose` unloading means long-lived daemons cannot hot-swap and reclaim memory from retired plugins in-process.
- **Cross-Language Reach:** Both `stabby` and `abi_stable` are fundamentally Rust-to-Rust solutions. If a plugin must be authored in Zig, C, or Roc, `extern "C"` or [WASI Preview 2 WIT](wasi-preview2-component-model.md) remains the only portable boundary today.

### Failure Modes in Long-Lived Daemons

1. **Unwind UB:** Any panic crossing an unguarded `extern "C"` symbol is immediate undefined behavior; both crates require explicit unwind-catching wrappers (`sabi_extern_fn` or `stabby::export` guards).
2. **Thread-Local & Allocator Mismatch:** Dropping a plugin-allocated object on a host thread after a plugin is unloaded—or mixing incompatible global allocators without a vtable (`AllocPrefix` / `RBox`)—causes heap corruption or use-after-unmap crashes.
3. **Silent Semver Drift:** Without `TypeReport` checks (`stabby`) or `RootModule` layout reflection (`abi_stable`), recompiling a plugin with a changed transitive struct silently corrupts stack frames.

## 4. Cross-Platform, Wasm & Android Implications

- **Wasm (`wasm32`):** Native `dlopen` plugins do not exist in standard Wasm sandboxes; instead, `stabby`'s `RustAlloc` enables compiling shared ABI crates cleanly to `wasm32`, while true dynamic multi-language composition on Wasm belongs to the [WASI Preview 2 Component Model](wasi-preview2-component-model.md) (WIT).
- **Android (`aarch64-linux-android`):** Android restricts executing downloaded `.so` files from writable app directories on modern API levels (W^X / SELinux policies) unless packaged inside the APK/AAB `lib/<abi>/` directory or run inside a sandboxed VM/Wasm runtime. Consequently, `stabby`/`abi_stable` are suited for _bundled_ native modules or desktop/server daemons, whereas dynamically fetched mobile plugins should target Wasm/WIT or Roc bytecode/Wasm.
- **Desktop & Server Daemons (Linux/macOS/Windows):** `stabby` is the strongest current option when plugins are Rust-only and require async `Future`s, closures, or compact niche-packed enums; `abi_stable` remains compelling when `Prefix`-based minor-version evolution of a startup-loaded `RootModule` is the primary requirement.

## 5. Epistemic Classification

### Verified Facts

- `ZettaScaleLabs/stabby` implements `#[stabby::stabby]` (`IStable`), compile-time optimal `repr(C)` ordering for non-generic structs, niche-optimized enums without `generic_const_exprs`, `#[stabby::export]` (`<fn>_stabbied(&TypeReport)`), `#[stabby::export(canaries)]`, `RustAlloc` with `AllocPrefix` (supporting `wasm32` and zero-realloc `Vec`/`Arc`/`Box` conversions), and MIRI testing.
- `abi_stable` provides Rust-to-Rust FFI for dynamic libraries loaded at program startup (explicitly without unloading support), `#[derive(StableAbi)]` runtime layout reflection, `#[sabi_trait]`, `RootModule`, `NonExhaustive` enums, `Prefix` types for minor-version evolution, and `sabi_extern_fn` abort-on-unwind protection.
- `crABI` is an ongoing Rust ecosystem design/research effort (led by Mara Bos and Jonathan Dönszelman) and is not a stabilized `rustc` feature.

### Vendor / Author Claims

- `stabby` maintainers document that `repr(stabby)` enums can be slower than std enums due to non-const niche logic unless workloads are memory-bandwidth bound, and position `stabby` as a more compact, async-capable successor to `abi_stable` for dynamic Rust plugins.
- Ecosystem discussions on Reddit and Hacker News frequently highlight `crABI` as the long-term compiler-backed ideal while noting that `extern "C"` and WASI Component Model/WIT dominate cross-language plugin ecosystems today.

### Open Questions & Speculation

- Whether `crABI` will eventually stabilize in `rustc` with cross-language adoption (e.g., Zig or Roc adopting `crABI` calling conventions), or remain Rust-centric while WASI WIT captures the cross-language plugin market.
- Whether `stabby`'s type-level layout checks incur noticeable compile-time overhead if adopted across dozens of `id` / `Fleet` plugin crates simultaneously.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`id`:** For desktop/server Rust-only native plugins that need async `Future` traits or zero-copy `Vec`/`Arc` sharing across a `dlopen` boundary, `stabby` provides a safer, MIRI-tested boundary than hand-rolled `extern "C"` shims. For Android and untrusted third-party extensions, `id` should continue preferring Wasm/WIT over native `.so` loading due to Android W^X/SELinux constraints.
- **`Roc`:** Because Roc compiles native platforms and apps across a C-compatible host/app ABI (`extern "C"`), `stabby` and `abi_stable` do not directly replace the Roc host ABI; however, `crABI`'s slice and tagged-union layout research is directly relevant to future zero-copy interop between Rust hosts (`id`) and Roc platform glue.
- **`Launchpad`:** When `Launchpad` distributes native desktop plugins or host extensions, embedding `stabby::export(canaries)` or `TypeReport` metadata in plugin manifests prevents silent ABI-mismatch crashes when host and plugin release cadences diverge.
- **`Super` & `Fleet`:** Long-lived `Fleet` and `Super` control-plane daemons that load optional native collectors or protocol drivers at startup can use `abi_stable`'s `RootModule` + `Prefix` versioning (when unloading is not required) or `stabby`'s `TypeReport` checks (when async traits and compact enums matter), keeping core binaries slim without sacrificing memory safety.

## 7. Primary Citations

- [GitHub — `ZettaScaleLabs/stabby`](https://github.com/ZettaScaleLabs/stabby)
- [GitHub — `ZettaScaleLabs/stabby` `CHANGELOG.md`](https://github.com/ZettaScaleLabs/stabby/blob/main/CHANGELOG.md)
- [Docs.rs — `abi_stable` Crate Documentation](https://docs.rs/abi_stable)
- [Docs.rs — `abi_stable::StableAbi` Derive Macro](https://docs.rs/abi_stable/latest/abi_stable/derive.StableAbi.html)
- [Status of the Rust ABI & `crABI` Discussion (r/rust)](https://www.reddit.com/r/rust/comments/1hnblpt/status_of_the_rust_abi_and_what_is_going_to/)
- [Rust Dynamic Linking (`stabby`, `abi_stable`, `crABI`) Discussion (Hacker News)](https://news.ycombinator.com/item?id=44925466)
- Internal Repository Cross-Links: [DLL Dynamic Linking & Stable ABI Boundaries](../software-tools/rust-zig-roc-stable-abi-dll-boundaries.md), [WASI Preview 2 Component Model](wasi-preview2-component-model.md)
