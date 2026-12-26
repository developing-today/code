# Wasmtime `v52.0.0` & December 2026 Security Wave: Pulley Opt-In, `*.cwasm` Compatibility Break, Fuel Hardening & WASI `0.3` / Record-Replay (Late 2026)

- **Slug**: `wasmtime-52-and-dec-2026-security-wave-pulley-cwasm-fuel-and-wasi-03-2026`
- **Lane**: `languages-apps-runtimes` (`lane3-b064`, single-file additive patch)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related**:
  - [WASI `0.3.0` to `0.3.1`: Completion Async, Streams, HTTP Middleware Worlds & `map<K, V>` (2026)](./wasi-030-to-031-completion-async-streams-http-middleware-worlds-and-map-2026.md)
  - [Wasmtime Component Model, WASI `0.3` Async & `jco` (2026 Refresh)](./wasmtime-component-model-wasi-03-async-and-jco-2026-refresh.md)
  - [Extism `v1.12` to Wasmtime `48` LTS: Plugin Pool, Fuel & Component Model Trade-Offs (2026)](./extism-v112-to-wasmtime-48-lts-2025-2026-wasm-plugin-pool-fuel-helm4-and-component-model-tradeoffs-2026.md)
  - [Rust `1.95` to `1.100`: `cfg_select`, `if let` Guards, Nightly Borrow Checker & Crates.io Security (2026)](./rust-195-to-1100-cfg-select-if-let-guards-nightly-borrow-checker-and-crates-io-security-2026.md)

## Executive Summary

**Wasmtime `v52.0.0`** (released **Dec 20, 2026**) caps a pivotal month for the Bytecode Alliance's flagship WebAssembly runtime, landing immediately after two dense December security-patch waves (**Dec 4**: `v51.0.1` / `v50.0.4` / `v48.0.11` LTS; **Dec 17**: `v51.0.2` / `v50.0.5` / `v48.0.12` LTS / `v36.0.25` LTS) that patched **20+ distinct GHSA advisories** spanning Cranelift LICM fuel amplification, Winch native stack-pointer desync, bulk-memory Spectre guards, WASI-HTTP `p2`/`p3` host-panic/stack-overflow vectors, and cross-thread GC root scanning ([Wasmtime GitHub Releases](https://github.com/bytecodealliance/wasmtime/releases)).

For our `id`, `Roc`, `Fleet`, `Super`, and `Launchpad` plugin and Nix/R2 build pipelines, `v52.0.0` introduces four high-impact operational changes: (1) **`*.cwasm` precompiled artifacts are no longer guaranteed compatible across patch releases** (`#15390`), (2) the **Pulley** no-JIT bytecode backend is no longer implicitly enabled on platforms with native Cranelift (`#15226`), (3) **WIT `map<K, V>`** (`#14801`), **memory watchpoints** (`#14775`), initial **record/replay** infrastructure (`#15183`, `#15187`, `#15412`), and **cold out-of-gas fuel blocks** (`#15537`) land alongside a **Rust `1.98.0` MSRV** (`#15252`), and (4) **`wasi-nn` is deprecated for removal in `v53`** (`#15448`).

## Architecture & What Changed in Wasmtime `v52.0.0`

### 1. Component Model, WASI `0.3` (`wasip3`) & Debugging / Record-Replay

- **WIT `map<K, V>` & `borrow<T>` adapter perf**: `v52.0.0` enables the Component Model and WIT `map<K, V>` type by default (`#14801`, matching WASI `0.3.1` ratified Aug 11, 2026) and optimizes component-to-component adapters carrying `borrow<T>` resources (`#15208`, `#15217`, `#15224`, `#15241`) ([Wasmtime GitHub Releases](https://github.com/bytecodealliance/wasmtime/releases), [WASI 0.3 Release Notes](https://wasi.dev/releases/wasi-p3)).
- **`wasip3` HTTP & embedding controls**: `wasmtime-wasi-http` exposes `http::Extensions` on `wasip3` `Request`/`Response` (`#15225`) and adds `default_send_request_with_tls_config` for per-embedding TLS parameters (`#15524`); `wasmtime-wasi-io` adds `Pollable::type_name` for debugging (`#15286`); `Linker::resource_concurrent` is removed (`#15399`); and `wasi-nn` is deprecated for removal in `v53` (`#15448`).
- **Deterministic debugging & record/replay**: Guest debugging gains **memory watchpoints** (`#14775`), retains breakpoints across component single-stepping (`#15182`), and adjusts breakpoint management (`#15185`) to support the initial **record/replay** infrastructure (`#15183`, `#15187`, `#15412`).
- **GC & Core Wasm correctness**: Adds `Unrooted<T>` for read-only `Store` GC references (`#15191`), migrates `Val`/`Ref` to `MaybeRooted<T>` (`#15228`), evaluates trapping active element segments before mutating tables so table init is atomic (`#15130`), and hardens subtype-check hashing against collisions (`#15255`).

### 2. Cranelift Codegen, Fuel Performance & Runtime Breaking Changes

- **Fuel & Cranelift codegen**: Marks the fuel out-of-gas block as cold (`#15537`), improving register allocation and hot-path throughput when fuel metering is active; groups basic blocks by loop during lowering for better live-range splitting (`#15161`); adds an option to place constant pools in data sections rather than inline next to functions (`#15344`); allows tail calls with matching signatures in non-tail calling conventions (`#15470`); and improves stack-limit checks under `signals-based-traps=n` (`#15392`).
- **`*.cwasm` patch compatibility dropped (`#15390`)**: Precompiled `.cwasm` caches must now be keyed on the exact `major.minor.patch` Wasmtime version (not just `major.minor`), preventing silent ABI/metadata drift after security patch releases.
- **Pulley opt-in (`#15226`) & Rust `1.98.0` MSRV (`#15252`)**: Pulley is no longer compiled in implicitly on platforms that already have a native Cranelift backend; cross-compilation or no-JIT mobile builds must enable the Pulley Cargo feature explicitly. Official `v52.0.0` release assets continue shipping `aarch64-android` CLI (`9.52 MB`) and C-API (`12.3 MB`) tarballs alongside `aarch64-linux`/`macos`.

## December 2026 Security Advisory Wave (`v36.0.25` / `v48.0.12` / `v50.0.5` / `v51.0.2`)

| Date / Release                                                          | Advisory ID(s)                                                                                                                           | Subsystem & Failure Mode                                                                                                                                                  | Operational Takeaway                                                                                                                   |
| ----------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| **Dec 17, 2026** (`v51.0.2`, `v50.0.5`, `v48.0.12` LTS, `v36.0.25` LTS) | `GHSA-2fwf-9c8x-wc25`                                                                                                                    | Cross-thread GC misses Wasm stack roots -> GC heap corruption / host panic                                                                                                | Upgrade immediately if using Wasm GC across threads                                                                                    |
| **Dec 17, 2026** (`v51.0.2`, `v50.0.5`, `v48.0.12` LTS)                 | `GHSA-pjcp-54pf-p75p`                                                                                                                    | **Winch** `table.copy`/`table.fill`/`table.init` desynchronize native SP -> guest can corrupt host memory                                                                 | Avoid Winch for untrusted multi-tenant plugins until hardened (see also Dec 21 `dev` `#15775` atomic SP fix in exception landing pads) |
| **Dec 17, 2026** (`v51.0.2`, `v50.0.5`, `v48.0.12`, `v36.0.25`)         | `GHSA-gcf4-4grr-pjg8`                                                                                                                    | Nested Wasm entry on an async fiber gets a fresh stack limit -> guest can abort host                                                                                      | Critical for re-entrant `wasip3` / async component hosts                                                                               |
| **Dec 4, 2026** (`v51.0.1`, `v50.0.4`, `v48.0.11` LTS)                  | `GHSA-pv4f-cfmc-gph7`, `GHSA-fc7q-w4mv-833p`                                                                                             | **Fuel DoS**: Cranelift LICM superlinear execution per fuel unit; zero-sized-type lists consume zero hostcall fuel                                                        | Never rely on fuel alone without epoch interruption / wall-clock deadlines for untrusted guests                                        |
| **Dec 4, 2026** (`v51.0.1`, `v50.0.4`, `v48.0.11` LTS)                  | `GHSA-2w65-gj86-pqc2`                                                                                                                    | Bulk memory ops (`memory.copy`, `memory.fill`) lacked Spectre bounds guards                                                                                               | Upgrade before running untrusted multi-tenant plugins in-process                                                                       |
| **Dec 4, 2026** (`v51.0.1`, `v50.0.4`, `v48.0.11` LTS)                  | `GHSA-wpp4-fx5c-2pjv`, `GHSA-grwg-pjfq-cww7`, `GHSA-m52w-cccm-qw7c`, `GHSA-ww46-ggg6-p7m4`, `GHSA-3w86-2w25-m799`, `GHSA-6f38-8qp3-g7gf` | Cranelift jump-offset / spillslot wrap; non-exported component module memory corruption; stale exit FP / `table.grow` call-hook segfaults; cross-thread stale stack limit | Patch all `v48` LTS and `v50`/`v51` hosts to `>= 48.0.12` / `>= 51.0.2` / `52.0.0`                                                     |
| **Dec 4, 2026** (`v51.0.1`, `v50.0.4`, `v48.0.11` LTS)                  | `GHSA-jhrw-5vg6-wjrr`, `GHSA-hp5q-cm98-8mcj`, `GHSA-gwgc-gc57-mv5f`, `GHSA-w2v8-7333-jx5p`                                               | `wasi-http` p2/p3: `BodyWithPrefix` host stack overflow, hyper header-name panic, short-body silent finish, writes past `Content-Length`                                  | Enforce strict HTTP header/body caps in `wasmtime-wasi-http` hosts                                                                     |

## Mobile, No-JIT & Pooling Allocator Pitfalls (Pulley on iOS / Android)

- **Pulley unlocks dynamic Wasm GC + EH without JIT**: Confirmed by Wasmtime maintainers (`#12251`), the **Pulley** interpreter supports **Wasm GC and Exception Handling** and neither generates nor jumps to native machine code at runtime—making it viable for dynamic plugin loading on iOS (where JIT is prohibited) and hardened Android targets ([Wasmtime Issue #12251](https://github.com/bytecodealliance/wasmtime/issues/12251)).
- **The 3.9 TiB pooling-allocator trap on mobile**: A Nov 2, 2026 production postmortem embedding Wasmtime + Pulley on iPhone 16 Pro (iOS 26.1, 8 GB RAM) documented a silent Rust `mmap` abort (`ENOMEM`, `os error 12`): server-oriented pooling defaults (`1,000` instances × `4 GiB` = **`3.9 TiB`** virtual address reservation) succeed lazily on macOS/Linux but fail immediately on mobile OSes (measured single-reservation ceiling on iPhone 16 Pro: **`5.2 GiB`**) ([Aarush Kandukoori — Pie on My iPhone](https://aarushkandukoori.com/posts/pie-on-my-iphone/)).
- **Mitigation**: On Android and iOS, either cap the pooling allocator explicitly (e.g., `4` slots × `128 MiB` to preserve fast instantiation under mobile virtual-memory limits) or use Wasmtime's on-demand allocator, and remember to opt into the Pulley backend explicitly starting in `v52.0.0` (`#15226`).

## Failure Modes, Trade-Offs & Evidence Boundaries

1. **Winch vs. Cranelift maturity gap**: Both `GHSA-pjcp-54pf-p75p` (Dec 17) and `#15775` (Dec 21, non-atomic SP update in exception landing pads exposing the live frame to async signals) show Winch's native stack-pointer handling is still shaking out low-level soundness bugs; production untrusted-plugin hosts (`Fleet` / `Launchpad`) should stay on **Cranelift** (or Pulley on no-JIT targets) rather than Winch for untrusted guests.
2. **Defense-in-depth beyond fuel**: `GHSA-pv4f-cfmc-gph7` (LICM fuel amplification) and `GHSA-fc7q-w4mv-833p` (ZST list zero-fuel stall) prove fuel accounting alone is not a hard DoS boundary; always pair fuel with **epoch interruption** + wall-clock timeouts.
3. **Evidence vs. speculation**: All `v52.0.0` PR numbers, `v51.0.2`/`v50.0.5`/`v48.0.12`/`v36.0.25` GHSA IDs, Rust `1.98.0` MSRV, `*.cwasm` compatibility change, Android tarball sizes, and mobile `mmap` ceilings (`5.2 GiB` iPhone 16 Pro) are verified directly from Wasmtime GitHub Releases, WASI `0.3` release docs, and the Nov 2026 mobile postmortem. Android 17 per-process `mmap` reservation ceilings for Wasmtime pooling allocators were not directly benchmarked in those sources and should be measured on target hardware.

## Concrete Relevance to Our Projects

- **Nix / Cloudflare R2 `.cwasm` Caching (`Fleet` / `Launchpad`)**: Key any precompiled `.cwasm` artifact cache on the **full `major.minor.patch` Wasmtime version** (plus target triple and CPU feature flags) now that `#15390` dropped cross-patch `.cwasm` compatibility.
- **`id` & `ROC Arcade` Plugins (Android / Desktop / Edge)**: Pin Wasmtime to **`v48.0.12` LTS** or **`v52.0.0+`** (minimum floor after the Dec 4 & Dec 17 security waves), keep **Cranelift + epoch interruption + fuel** for server/desktop plugins, explicitly enable **Pulley** + bounded pooling (`<= 4 × 128 MiB`) for no-JIT mobile targets, and track Wasmtime's landing **record/replay** (`#15183`–`#15412`) for deterministic `ROC Arcade` cartridge bug reproduction.
- **Rust MSRV alignment**: Wasmtime `v52.0.0` requires **Rust `1.98.0`**, which fits cleanly inside our existing Rust `1.95`–`1.100` workspace roadmap.

## Newly Queued Follow-Ups (`lane3-b065+`)

- `wasmtime-record-replay-and-guest-watchpoints-for-deterministic-roc-arcade-debugging-2027` (`r2` candidate — follow-up once `#15183`/`#15412` record/replay stabilizes).
- `wit-bindgen-051-to-054-wasip3-rust-and-kotlin-async-component-bindings-2026` (`r2` candidate — `wit-bindgen` WASI `0.3` `stream<T>`/`future<T>`/`map<K,V>` codegen).
- `cranelift-constant-pool-data-sections-and-cold-fuel-benchmarks-2026` (`r2` candidate — quantifying `#15344` + `#15537` codegen and fuel-overhead impact).

## Citations

- [Wasmtime GitHub Releases (`v52.0.0`, `v51.0.2`, `v50.0.5`, `v48.0.12`, `v36.0.25`, `v51.0.1`, `dev` `#15775`, Dec 2026)](https://github.com/bytecodealliance/wasmtime/releases)
- [WASI `0.3` Release Overview (`0.3.0` & `0.3.1`, `wasi.dev`)](https://wasi.dev/releases/wasi-p3)
- [Bytecode Alliance — WASI `0.3` Launched (Jun 11, 2026)](https://bytecodealliance.org/articles/WASI-0.3)
- [Wasmtime Issue `#12251` — Pulley Interpreter Support for Wasm GC & Exception Handling on iOS (Jan 2026)](https://github.com/bytecodealliance/wasmtime/issues/12251)
- [Aarush Kandukoori — My iPhone Has 8 GB. The Engine Asked for 4 TB. (Pulley & Pooling Allocator Postmortem, Nov 2, 2026)](https://aarushkandukoori.com/posts/pie-on-my-iphone/)
