# Embedded JavaScript Runtimes (2025–2026): `QuickJS-NG` / `rquickjs` (`RUSTSEC-2026-0709`) vs. Pure-Rust `Boa v0.22`, `Brimstone`, and `Hermes V1` for `id`, `launchpad`, and Android

- **Status**: Living Research Entry (Producer-complete, statically audited)
- **Category**: Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Last Verified**: 2026-12-26
- **Related Issue**: `Refs #20785`
- **Companion Entries**:
  - [Deno 2.0–2.9 & Oct 2026 Cloudflare Acquisition vs. Bun 1.4 & Node.js](./deno-20-to-29-and-oct-2026-cloudflare-acquisition-celld-self-hosted-workerd-runtime-sunset-jsr-migration-and-vs-bun-14-nodejs-for-launchpad-id-and-fleet-2026.md)
  - [Bun 1.3.14–1.4 (Aug 2026) Zig-to-Rust Runtime Rewrite & Memory Safety](./bun-1314-to-14-aug-2026-zig-to-rust-runtime-rewrite-memory-safety-raii-leak-fixes-native-web-streams-and-lto-attribution-for-id-launchpad-and-roc-2026.md)
  - [Extism v1.12 to Wasmtime 48 LTS: Wasm Plugin Pool, Fuel & Component Model Trade-Offs](./extism-v112-to-wasmtime-48-lts-2025-2026-wasm-plugin-pool-fuel-helm4-and-component-model-tradeoffs-2026.md)
  - [Wasmtime 52 & Dec 2026 Security Wave: Pulley, `.cwasm`, Fuel, and WASI 0.3](./wasmtime-52-and-dec-2026-security-wave-pulley-cwasm-fuel-and-wasi-03-2026.md)
  - [Hyperlight-Wasm 0.2.0 Double Sandbox vs. Bare Wasmtime](./hyperlight-wasm-020-double-sandbox-vs-bare-wasmtime-for-fleet-and-roc-plugins-2026.md)
  - [`cargo-deny` 0.21–0.22.3 & `cargo-vet` 2026 Supply-Chain Security](./cargo-deny-021-to-0223-and-cargo-vet-2026-rust-supply-chain-expiry-waivers-audit-feed-lag-and-safe-io-limits-2026.md)
  - [Android 16 KB Page-Size Enforcement (2025–2027) & Rust/Zig `.so` Packaging](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)

## Executive Summary

Embedding a lightweight JavaScript engine inside a Rust host, Android app, or edge binary avoids V8's multi-tens-of-megabytes footprint and JIT W^X restrictions—but late-2026 security and runtime milestones have fundamentally reshaped the build-vs-buy trade-off:

1. **In-Process C Engines Carry Live Host-RCE Risk (`RUSTSEC-2026-0709`, Dec 22, 2026)**: `rquickjs-sys < 0.15.0` vendored an untagged `quickjs-ng` snapshot (misleadingly stamped `QJS_VERSION 0.16.2`) missing six memory-safety fixes landed upstream on `2026-11-15`, including `list_del()` use-after-free bugs that enable arbitrary pointer writes and were **exploited in the wild against a production service in December 2026 to achieve native code execution in the host process** ([RustSec RUSTSEC-2026-0709](https://rustsec.org/advisories/RUSTSEC-2026-0709)). Worse, those fixes are absent from every tagged `quickjs-ng` release through `v0.18.0`, leaving system-linked `quickjs-ng` tarballs exposed unless patched or isolated outside the host process.
2. **Pure-Rust `Boa v0.22` Crossed 95.60% Test262 With Register VM & Polymorphic Inline Caches**: Released August 27, 2026, `boa-dev/boa v0.22` eliminates C-FFI memory corruption while jumping to **95.60% Test262 conformance** (up from 94.12% in `v0.21` and 89.92% in `v0.20`), combining the `v0.21` register-based VM + NaN-boxed `JsValue` with a Polymorphic Inline Cache (PIC), default-enabled `Temporal`, `boa_wintertc` migration, and `PanicError` panic removal ([GitHub `boa-dev/boa` Releases](https://github.com/boa-dev/boa/releases); [NewReleases `boa v0.22`](https://newreleases.io/project/github/boa-dev/boa/release/v0.22)). Its main drawback is a ~23 MB release binary when bundled with ~10.7 MB of `icu_provider` Unicode tables ([Hacker News Brimstone/Boa comparison, Nov 16, 2025](https://news.ycombinator.com/item?id=45944337)).
3. **Wasm-Sandboxed `QuickJS-NG` & `Hermes V1` Fill the Two Extremes**: For untrusted JS execution where C speed/size matters, compiling `quickjs-ng` + `rquickjs` to `wasm32-wasip1` inside `Wasmtime` (as in LangChain's `quickjs-rs` `0.3.0`–`0.4.0`, [PyPI `quickjs-rs`](https://pypi.org/project/quickjs-rs/0.3.0/)) turns a host-RCE UAF into a contained Wasm trap. For Android mobile apps, Meta's **Hermes V1** (shipping bytecode precompilation + experimental configurable JIT ahead of Static Hermes) remains the mobile-tuned baseline ([Callstack Hermes V1](https://www.callstack.com/events/hermes-v1-what-it-is-what-it-isnt-and-whats-next)).

## Runtime Comparison Matrix (Late 2026)

| Engine / Binding                                  | Language & ABI                            | Latest Verified Version (2026)                                             | Test262 Conformance                                                                                       | Footprint & Memory Model                                                            | Untrusted JS Isolation Posture                                                                 |
| :------------------------------------------------ | :---------------------------------------- | :------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------- |
| **`QuickJS-NG`** (`rquickjs` / `rquickjs-sys`)    | C (C-ABI / `cc` vendored or `.so`)        | `0.19.0` (Dec 23, 2026); `rquickjs-sys >= 0.15.0`                          | **83.5%** (`44,857 / 53,730`; 90.3% stress, [ComplyECMA](https://comply-ecma.kumagi.com/engine/quickjs/)) | Very small binary & ~3 MB RAM class; manual C refcounting + cycle GC                | **High risk in-process** (`RUSTSEC-2026-0709` UAF -> host RCE); isolate via Wasm or OS process |
| **`QuickJS-NG` in Wasmtime** (e.g., `quickjs-rs`) | C compiled to `wasm32-wasip1` + Rust host | `0.4.0` (Dec 10, 2026, [PyPI](https://pypi.org/project/quickjs-rs/0.3.0/)) | Matches guest `quickjs-ng`                                                                                | ~811 KB guest wheel + Wasmtime host                                                 | **Strong**: Wasm linear-memory + fuel bounds contain C memory bugs                             |
| **`Boa` (`boa_engine`)**                          | Pure Rust (zero C FFI)                    | `v0.22` (Aug 27, 2026, [GitHub](https://github.com/boa-dev/boa/releases))  | **95.60%** (`v0.22`; up from 94.12% in `v0.21`)                                                           | ~23 MB release binary with ~10.7 MB `icu_provider` tables; register VM + NaN-boxing | **Memory-safe host**: eliminates UAF/RCE; still needs fuel/step limits + `PanicError` handling |
| **`Brimstone`**                                   | Pure Rust (zero C FFI)                    | Active ES2025 engine (late 2025–2026)                                      | ~97% (community-reported, [HN](https://news.ycombinator.com/item?id=45944337))                            | ~6.3 MB release binary (omits bundled ICU tables)                                   | **Memory-safe host**, but single-author maturity risk (needs audit before production)          |
| **`Hermes V1` / `Static Hermes`**                 | C++ (JNI/JSI on Android)                  | Hermes V1 (2026; Static Hermes in dev)                                     | Mobile/RN ES subset (documented incompatibilities)                                                        | Precompiled bytecode (~40% faster TTI vs. JSC on Android); optional JIT             | Built for trusted app bundles, not hostile multi-tenant user scripts                           |

## Deep Dive 1: `QuickJS-NG` Evolution & `RUSTSEC-2026-0709` Failure Mode

### Feature Modernization & Breaking Removals (`0.14` → `0.19`)

`QuickJS-NG`—the community-maintained fork of Fabrice Bellard's QuickJS—accelerated ES2023–2025 adoption across embedded and cross-platform hosts (including Cisco RoomOS 27.0 and Flutter's `quickjs_engine` bundling `0.14.0` across Android/iOS/desktop to eliminate QuickJS-vs-JSC platform divergence, [Webex RoomOS Notes, Dec 8, 2026](https://help.webex.com/article/6ger7db/Release-notes-for-RoomOS-software-software-Release-notes?JHDONinC5zim8=iz0yATXXQw7w6l); [pub.dev `quickjs_engine 0.2.0`, Dec 17, 2026](https://pub.dev/packages/quickjs_engine/versions/0.2.0)):

- **Added Standard Features**: `top-level await`, `using` / `await using` (`Symbol.dispose` / `Symbol.asyncDispose`), class static initializer blocks, and RegExp `d` / `v` flags.
- **Hardened Limits & Removals**: Removed non-standard QuickJS extensions (`BigFloat`, `BigDecimal`, `"use math"`, operator overloading, SpiderMonkey-style `Error.fileName`/`Error.lineNumber`), capped compiled RegExp bytecode at **64 MiB** (throwing `SyntaxError` instead of OOM-crashing), and enabled execution-timeout aborts for catastrophic-backtracking regular expressions.

### Anatomy of `RUSTSEC-2026-0709` (Dec 22, 2026)

[RUSTSEC-2026-0709](https://rustsec.org/advisories/RUSTSEC-2026-0709) exposes two critical operational pitfalls for Rust projects embedding C runtimes via `*-sys` crates:

1. **Silent Version-String Skew in Vendored Snapshots**: `rquickjs-sys < 0.15.0` vendored an untagged upstream `quickjs-ng` commit while `quickjs.h` reported `QJS_VERSION 0.16.2`. Dependency scanners auditing only `QJS_VERSION` falsely reported zero exposure even though six memory-safety fixes (landed upstream `2026-11-15`) were absent and reproducible under `-DQJS_ENABLE_ASAN=ON`.
2. **Arbitrary Pointer Write via `list_del()` UAF**: Multiple bugs reached `list_del()` on freed memory, reading `prev` and `next` pointers from reclaimed attacker-controlled allocations to write a chosen pointer to a chosen address. A bug of this class in `rquickjs-sys 0.14.0` was **actively exploited in the wild in December 2026** to gain native host RCE.
3. **Tagged Tarball Lag**: Because the fixes were not yet in any tagged `quickjs-ng` release through `v0.18.0`, linking a system `quickjs-ng` package instead of upgrading to `rquickjs-sys >= 0.15.0` (or `0.19.0+` once verified) left hosts vulnerable.

**Mandatory Architectural Rule**: Never run untrusted JavaScript inside an in-process C engine (`rquickjs` / `quickjs-ng`) in `id`, `launchpad`, or `fleet`. If QuickJS-NG is required for size or ecosystem reasons, run it out-of-process or compiled to `wasm32-wasip1` inside `Wasmtime` with strict fuel and linear-memory caps.

## Deep Dive 2: Pure-Rust `Boa v0.21`–`v0.22` & Emerging `Brimstone`

### `Boa` Architectural Leap (`v0.21` Oct 2025 → `v0.22` Aug 2026)

Historically, pure-Rust JS engines trailed C engines on both spec compliance and throughput. Over 2025–2026, `boa_engine` closed much of that gap ([GitHub `boa-dev/boa` Releases](https://github.com/boa-dev/boa/releases)):

- **`v0.21` (Oct 21, 2025)**: Migrated from a stack-based VM to a **register-based VM**, switched `JsValue` to **NaN-boxing** to shrink value footprint, added `Float16` TypedArray/DataView/Math support, `Atomics.waitAsync`, `Array.fromAsync`, and reached **94.12% Test262**.
- **`v0.22` (Aug 27, 2026)**: Upgraded Monomorphic Inline Caches to **Polymorphic Inline Caches (PIC)**, enabled **`Temporal`** by default, reached **95.60% Test262** (beating `QuickJS-NG`'s 83.5% on ComplyECMA), began migrating `boa_runtime` to **`boa_wintertc`** (aligning with WinterTC server/edge runtime APIs), and began replacing internal panics with catchable **`PanicError`** variants.
- **Wasm & Cross-Platform**: Patch releases in March 2026 fixed non-JS Wasm target compatibility (`#4528`), making `boa_engine` viable inside `wasm32` targets as well as native Linux/macOS/Windows/Android binaries without a C cross-compiler (`zig cc` / NDK clang) or 16 KB ELF C-runtime quirks.

### The Binary Size Trade-Off (`Boa` vs. `Brimstone`)

Community release builds benchmarked in late 2025 measured `Boa` at **~23 MB** versus **~6.3 MB** for single-author pure-Rust ES2025 engine **Brimstone** ([Hacker News, Nov 16, 2025](https://news.ycombinator.com/item?id=45944337)). Roughly **~10.7 MB** of Boa's source footprint comes from compiled-in `boa/core/icu_provider` Unicode/Intl tables. For `id` Android APKs or size-sensitive CLI tools, feature-gating `intl` / externalizing ICU data in `boa_engine` is essential before shipping.

## Deep Dive 3: `Hermes V1` / `Static Hermes` & Android Mobile Context

On Android, **Hermes** takes an ahead-of-time bytecode compilation strategy (analogous to D8 for Dalvik/ART) that cuts startup parse overhead and improves time-to-interactive by ~40% over JSC ([Medium RN 2015–2026 Guide](https://medium.com/@mayoorrnikam/react-native-architecture-a-complete-guide-for-android-developers-2015-2026-bfa5711b659f)). In 2026, Meta clarified that **Hermes V1** is the production evolution shipping interpreter optimizations and experimental per-device-class JIT, while **Static Hermes** (AOT-compiling typed JS to native code) remains in development ([Callstack Hermes V1](https://www.callstack.com/events/hermes-v1-what-it-is-what-it-isnt-and-whats-next)). Because Hermes assumes trusted app bundles and couples tightly to C++/JSI/JNI builds, it is a poor fit for Rust-first apps (`id` Android via UniFFI/Diplomat) compared to pure-Rust `Boa` or Wasmtime-isolated scripts.

## Concrete Recommendations for `developing-today/code`

1. **Default to Pure-Rust `Boa v0.22+` (With `intl` Audited) for In-Process Rust Scripting**: Whenever `id`, `launchpad`, or `roc-arcade` needs lightweight in-process JS evaluation (e.g., user transforms, theme/layout rules, or WinterTC-aligned glue), prefer `boa_engine >= 0.22` over `rquickjs` to eliminate C-FFI UAF host-RCE exposure and simplify Nix/Android cross-compilation. Audit `intl` feature flags and binary bloat (`cargo-bloat`) before shipping on Android.
2. **Enforce `cargo-deny` + Wasmtime Isolation If `rquickjs-sys` Ever Enters the Tree**: Block `rquickjs-sys < 0.15.0` via `cargo-deny` (`RUSTSEC-2026-0709`), and require out-of-process or `wasm32-wasip1` + `Wasmtime` fuel-metered isolation for any untrusted JS executed on `QuickJS-NG`.
3. **Prefer Wasm Component Model (`Wasmtime 52+` / `WASI 0.3`) for General Untrusted Plugins**: For multi-language user plugins (Rust, Zig, Roc, or JS compiled via `jco`/ComponentizeJS), keep the primary plugin boundary on Wasmtime + WASI 0.3 rather than maintaining a bespoke JS FFI surface.
4. **Track `Brimstone`, `MicroQuickJS`, and Zig `zjs` as Watchlist Candidates**: Re-evaluate `Brimstone` once it achieves multi-maintainer stability and formal fuzzing coverage, and track `MicroQuickJS` (~10 kB RAM ES5 subset) and Zig `zjs` (`aneryu/zjs`) for ultra-constrained embedded/hardware targets.

## Verification Checklist for Future Implementation PRs

- [ ] Verify `cargo-deny` ruleset rejects `rquickjs-sys < 0.15.0` (`RUSTSEC-2026-0709`) across all workspaces.
- [ ] Measure stripped release binary delta of `boa_engine 0.22` with and without `intl` (`icu_provider`) on `x86_64-unknown-linux-gnu` and `aarch64-linux-android`.
- [ ] Verify instruction/step-count execution caps and `PanicError` containment against adversarial infinite-loop and deep-recursion JS inputs before exposing any embedded JS evaluator to untrusted scripts.
