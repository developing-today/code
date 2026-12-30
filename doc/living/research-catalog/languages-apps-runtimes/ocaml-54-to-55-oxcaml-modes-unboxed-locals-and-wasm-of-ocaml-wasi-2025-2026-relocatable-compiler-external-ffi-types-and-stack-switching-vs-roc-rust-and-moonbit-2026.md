# OCaml `5.4`–`5.5.1`, OxCaml (`5.4.0+ox` Modes, Unboxed Layouts & Local Allocations) & `wasm_of_ocaml` WASI (2025–2026) vs. Roc, Rust & MoonBit

- **Category**: Languages, Apps & Runtimes — Functional Systems Languages, Memory Modes & WasmGC/WASI
- **Catalog Track**: Research Library Lane 3 — Languages, Apps & Runtimes (`Refs #20785`)
- **Last Verified**: 2026-12-27
- **Primary Subjects**: OCaml `5.4.0`–`5.5.1` (relocatable compiler, module-dependent functions, `type t = external "name"` FFI types), `opam 2.5`/`2.6`, `Dune 3.21`, Jane Street **OxCaml** (`5.4.0+ox`), **`wasm_of_ocaml`** (WasmGC & WASI PR `#1831`)
- **Comparison Baselines**: Roc, Rust `1.100`, Zig `0.17`, MoonBit `1.0-rc`, Gleam `1.19`, Go `1.26`–`1.27`, Wasmtime `52`

## Executive Summary

Between early 2025 and late 2026, the OCaml ecosystem delivered three converging advances that matter directly to ML-family language design (**Roc**), low-latency systems engineering (**Rust**/**Zig**), reproducible toolchains (**Nix**), and WebAssembly (**WasmGC/WASI**):

1. **Upstream OCaml `5.4.0` (Oct 2025) -> `5.5.0` (Jul 2026) -> `5.5.1` (2026)**: Landed **Relocatable OCaml** (merged Dec 2025, shipped in `5.5.0`) so compiler toolchains and `opam` switches can move or clone across filesystem paths without recompilation—eliminating a longstanding Nix/binary-cache pain point—alongside **module-dependent functions** and **external FFI types** (`type t = external "name"`, PR `#13712`) that make opaque C-FFI types provably distinct in GADT refutation ([OCaml Platform Newsletter Jan 2026](https://ocaml.org/news/platform-2026-01); [OCaml 5.5.0 Beta Discuss](https://discuss.ocaml.org/t/first-beta-release-of-ocaml-5-5-0/18006); [OCaml Changelog](https://ocaml.org/changelog)).
2. **Jane Street OxCaml (`5.4.0+ox`, Public Open-Source Release 2025–2026)**: Opened Jane Street's production-quality experimental OCaml compiler to the public with **modes** (locality, linearity, portability, uniqueness), **stack/local allocations** (`local`/`stack_` inference + transitive `exclaves`), **unboxed types & kinds/layouts**, and **data-race-free multicore parallelism** (`Capsule` API). By February 2026, community systems work demonstrated zero-heap-allocation HTTP/1.1 parsing (`httpz`) in functional ML code ([Tarides OxCaml Explained](https://tarides.com/blog/2025-07-09-introducing-jane-street-s-oxcaml-branch/); [ICFP 2025 OxCaml Tutorial](https://anil.recoil.org/notes/icfp25-oxcaml); [Zero-Alloc `httpz` Webserver, Feb 2026](https://anil.recoil.org/notes/oxcaml-httpz)).
3. **`wasm_of_ocaml` (WasmGC Release Early 2025 + WASI Prototype Jun 2026)**: Brought production WasmGC compilation to OCaml (notably compiling MoonBit's own `moonc`/`moonfmt`/`mooninfo` compiler toolchain to Wasm on Node.js 24+ per [MoonBit Wasm Toolchain](https://www.moonbitlang.com/blog/moonbit-wasm-toolchain)) and added a ~5,200-line WASI backend prototype (PR `#1831`, Jun 2026) tested in CI on Wizard, Wasmtime, and Node.js—while exposing a sharp runtime split between native stack-switching effects (`--effects=native` on Wizard) and CPS fallback (`--effects=cps` on Wasmtime/Node) ([Backstage OCaml, Jun 9, 2026](https://ocaml.org/backstage)).

**Strategic Fit for `developing-today/code`**: Do **not** add OCaml/OxCaml as a production runtime alongside Rust, Zig, and Roc in `id`, `Fleet`, or `Launchpad`—OxCaml's fast-moving experimental extensions and `Base`-only mode annotations add ecosystem fragmentation without replacing Rust's `no_std`/Android/C-ABI reach. **Do** mine OxCaml's mode/layout design, OCaml `5.5`'s `type t = external` FFI soundness model, and `wasm_of_ocaml`'s WASI stack-switching lessons for **Roc** platform ergonomics and Wasm runtime planning.

## 1. Upstream OCaml `5.4`–`5.5.1` & Platform Toolchain (`opam 2.5`/`2.6`, `Dune 3.21`)

| Milestone                     | Date                   | Verified Highlights & Impact                                                                                                                                                                                                                                                                            |
| ----------------------------- | ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **OCaml `5.4.0`**             | Oct 9, 2025            | Matured OCaml 5 multicore & effect-handler baseline ([OCaml 5.4.0 Discuss](https://discuss.ocaml.org/t/ocaml-5-4-0-released/17365)).                                                                                                                                                                    |
| **Relocatable OCaml Merged**  | Dec 2025 (in `5.5.0`)  | Compiler/tools no longer hardcode install prefixes; enables switch cloning, portable binary distributions, and cleaner Nix packaging ([OCaml Platform Newsletter Jan 2026](https://ocaml.org/news/platform-2026-01)).                                                                                   |
| **`opam 2.5.0` & `2.6.0-rc`** | Jan–Sep 2026           | Incremental `opam` file parsing (up to 70% faster `opam update`), reproducible `opam-full-*.tar.gz` archives, full static OpenBSD binary, dropped `cmdliner` co-install blocker ([OCaml Platform Newsletter](https://ocaml.org/news/platform-2026-01); [Backstage OCaml](https://ocaml.org/backstage)). |
| **`Dune 3.21.0`**             | Jan 16, 2026           | OxCaml `library_parameter` stanza & parameterized libraries, Linux Copy-on-Write (Btrfs/ZFS/XFS), `(lang rocq)` for Rocq 9.0+, `dune promotion show` ([OCaml Platform Newsletter](https://ocaml.org/news/platform-2026-01)).                                                                            |
| **OCaml `5.5.0` & `5.5.1`**   | Jul 2, 2026 (+ bugfix) | Shipped relocatable compiler, module-dependent functions (reducing boilerplate functors), and `type t = external "name"` (PR `#13712`) for sound FFI type discrimination ([OCaml 5.5.0 Beta Discuss](https://discuss.ocaml.org/t/first-beta-release-of-ocaml-5-5-0/18006)).                             |

**Why `type t = external "name"` Matters for FFI Soundness**: Previously, two abstract types defined in the same OCaml module were treated as provably unequal inside that module but potentially equal outside it, breaking GADT refutation on opaque C-FFI pointers. OCaml `5.5` removes that inconsistency and lets bindings declare distinct external C types (`type mp_int = external "mpz_t"`, `type mp_float = external "mpf_t"`) that remain provably unequal across module boundaries without wrapper-constructor boxing overhead ([OCaml 5.5.0 Beta Discuss](https://discuss.ocaml.org/t/first-beta-release-of-ocaml-5-5-0/18006)).

## 2. OxCaml (`5.4.0+ox`): Modes, Local Allocations, Unboxed Layouts & Uniqueness

Jane Street's **OxCaml** answers a foundational systems-language question: _Can a garbage-collected ML language achieve predictable, zero-allocation, data-race-free multicore performance without rewriting in Rust or C++?_ ([Tarides OxCaml Explained](https://tarides.com/blog/2025-07-09-introducing-jane-street-s-oxcaml-branch/); [ICFP 2025 OxCaml Tutorial](https://anil.recoil.org/notes/icfp25-oxcaml)):

1. **Modes (Orthogonal to Types)**:
   - While types describe _what_ a value is, **modes** describe _how_ it may be used:
     - **Locality (`local` vs. `global`)**: Local values cannot escape their region and are allocated on the **stack** instead of the GC heap (`local`/`stack_` inference runs automatically, with transitive `exclaves` permitting allocation in a caller's region).
     - **Uniqueness**: Guarantees only a single reference exists so values can be consumed or mutated in place without aliasing or use-after-free.
     - **Linearity & Portability**: Restricts functions to at-most-once invocation or checks cross-domain thread safety for data-race-free parallelism alongside the `Capsule` API.
2. **Unboxed Types & Kinds (Layouts)**:
   - Every type carries a **kind** describing its runtime memory/register layout and modal bounds, letting hot loops pass unboxed floats, integers, and flat structs in registers without OCaml's historical uniform tagged-word boxing penalty.
3. **Empirical Systems Proof (`httpz`, Feb 2026)**:
   - Anil Madhavapeddy demonstrated `httpz`, a zero-heap-allocation HTTP/1.1 parser in OxCaml combining unboxed types, local allocations, and mutable local variables—also noting that OxCaml's descriptive type/mode errors work well with coding agents ([Zero-Alloc `httpz` Webserver](https://anil.recoil.org/notes/oxcaml-httpz)).
4. **Adoption Risks & Failure Modes**:
   - **Stdlib Split**: OCaml's upstream `Stdlib` is not mode-annotated, whereas Jane Street's `Base` (`with-extensions` branch) is—meaning OxCaml users effectively must commit to `Base` and Jane Street's patched `opam` repository ([ICFP 2025 OxCaml Tutorial](https://anil.recoil.org/notes/icfp25-oxcaml)).
   - **Three-Tier Upstreaming Uncertainty**: Only a subset of OxCaml features (e.g., labelled tuples, immutable arrays) are near-term upstream candidates; local modes remain moving targets, and features like block indices are Jane-Street-specific and unlikely to upstream.

## 3. `wasm_of_ocaml` (WasmGC & WASI PR `#1831`): Stack Switching vs. CPS

`wasm_of_ocaml` compiles OCaml bytecode to **WasmGC**, enabling browser and standalone Wasm deployment without shipping a C GC runtime inside linear memory:

- **Production Validation**: MoonBit ships its entire compiler toolchain (`moonc`, `moonfmt`, `mooninfo`) compiled via `wasm_of_ocaml` for Node.js 24+ (WasmGC required) ([MoonBit Wasm Toolchain](https://www.moonbitlang.com/blog/moonbit-wasm-toolchain)).
- **WASI Prototype (PR `#1831`, Jun 2026)**: Authored by Jérôme Vouillon (~5,200 lines across 90 files), adding `--enable wasi`, default `exnref` exceptions, a WASI virtual filesystem (`fs.wat`), minimal `libc.c`, and CI coverage on **Wizard**, **Wasmtime** (`wasmtime -W=all-proposals=y`), and **Node.js** ([Backstage OCaml](https://ocaml.org/backstage)).
- **Critical Runtime Gap (Effects & Stack Switching)**: Programs using OCaml 5 effect handlers run with `--effects=native` on Wizard (which implements Wasm 3.0 stack switching), **but must fall back to `--effects=cps` on Wasmtime and Node.js** because neither yet ships GC-integrated stack switching in a stable build. Tarides noted the WASI branch works in CI but still lacks a production sponsor to carry it to release.

## 4. Comparative Matrix vs. Roc, Rust, MoonBit, Gleam & Go

| Dimension                           | OCaml `5.5` + OxCaml `5.4+ox`                                                      | Roc                                                 | Rust `1.100`                                   | MoonBit `1.0-rc`                       | Go `1.26`–`1.27`                   |
| ----------------------------------- | ---------------------------------------------------------------------------------- | --------------------------------------------------- | ---------------------------------------------- | -------------------------------------- | ---------------------------------- |
| **Memory Model**                    | Tracing GC (multicore) + OxCaml stack/local/uniqueness modes                       | Automatic RC + in-place mutation (Morpheus/Perceus) | Ownership / borrow checker (zero GC)           | WasmGC (web) / RC (native)             | Tracing GC (Green Tea GC in 1.26+) |
| **Zero-Alloc / Unboxed Control**    | Standard OCaml: boxed; **OxCaml: unboxed layouts + stack locals**                  | Unboxed primitives/records; platform-managed host   | Full stack/inline layout control               | Value structs / WasmGC structs         | Escape analysis + value structs    |
| **Concurrency / Effects**           | OCaml 5 domains + effect handlers; OxCaml data-race-free modes                     | Pure functional app + platform-driven tasks/effects | `Send`/`Sync` + `async`/`await` (Tokio)        | Structured async / Wasm                | Goroutines + channels              |
| **Wasm / WASI Story**               | `wasm_of_ocaml` WasmGC (prod); WASI PR `#1831` prototype (CPS effects on Wasmtime) | Linear-memory Wasm target (host-agnostic)           | Tier-1/2 `wasm32` + WASI 0.3 / Component Model | First-class WasmGC + WIT               | `wasm32`/`wasip1` (larger runtime) |
| **Toolchain / Nix Fit**             | **Relocatable OCaml 5.5** + `opam 2.5` + `Dune 3.21`                               | Single-binary Zig-based compiler                    | Cargo + `rust-lld` + Nix overlays              | `moon` (SSPL compiler boundary caveat) | Single self-contained Go toolchain |
| **Role in `developing-today/code`** | Design reference for Roc/FFI; not a core repo runtime                              | Primary functional app/arcade language              | Primary systems/host/Android/FFI language      | Watched WasmGC benchmark               | Secondary infra/service benchmark  |

Cross-references in this catalog:

- WasmGC & functional peers: [MoonBit 0.8–1.0-rc WasmGC, Native LLVM & SSPL Boundary](./moonbit-08-to-10-rc-2025-2026-wasm-gc-native-llvm-wit-bindgen-map-moon-prove-why3-sspl-boundary-vs-roc-rust-and-zig-2026.md) and [Gleam 1.16–1.19 Erlang Abstract Forms & Wasm Compiler API](./gleam-116-to-119-erlang-abstract-forms-ts-ffi-and-wasm-compiler-api-2026.md).
- Wasm 3.0 stack switching & Wasmtime: [Binaryen `wasm-opt` 125–134a Wasm 3.0 Stack Switching](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md) and [Wasmtime 52 & WASI 0.3](./wasmtime-52-and-dec-2026-security-wave-pulley-cwasm-fuel-and-wasi-03-2026.md).
- Nix caching & GC systems peers: [Nix, Lix & Cloudflare R2 Binary Cache](./nix-lix-and-cloudflare-r2-binary-cache-2026.md) and [Go 1.26–1.27 Green Tea GC & 30% Faster cgo](./go-126-to-127-2026-green-tea-gc-30pct-faster-cgo-encoding-json-v2-crypto-mldsa-and-small-alloc-paths-vs-rust-and-zig-for-fleet-and-id-2026.md).

## 5. Concrete Takeaways for `developing-today/code` (Roc, Rust & Nix)

1. **Apply OxCaml's Locality/Uniqueness Insights to Roc Platform & Hot-Path Design**:
   - OxCaml proves that separating _value locality_ (stack vs. escaping heap) from _type identity_ unlocks zero-allocation parsers in ML without Rust's full borrow-checker ergonomics. When designing Roc platform boundaries (e.g., frame-scoped arcade state or packet parsing), prefer explicit region/arena-scoped host buffers over per-frame heap allocations.
2. **Adopt Distinct Nominal Opaque Handles Across C-ABI Boundaries**:
   - OCaml `5.5`'s `type t = external "name"` fix mirrors a recurring FFI footgun in Rust/Zig/Roc bindings: never alias multiple opaque C pointers to the same raw `*mut c_void` or identical newtype—use distinct zero-sized marker types so the compiler refutes accidental handle swaps at compile time.
3. **Keep Linear-Memory Wasm/WASI 0.3 Over WasmGC for `id` & `Fleet` Plugins**:
   - `wasm_of_ocaml`'s WASI prototype highlights that **GC-integrated stack switching is still absent from stable Wasmtime and Node.js**, forcing CPS transforms for effect-heavy code. Rust/Zig/Roc linear-memory Wasm targeting WASI 0.2/0.3 Component Model remains the safer, lower-friction choice for `id` and `Fleet` edge plugins today.

## Sources

- [OCaml Platform Newsletter: November 2025 to January 2026 (Relocatable OCaml, opam 2.5.0, Dune 3.21.0)](https://ocaml.org/news/platform-2026-01)
- [OCaml Changelog (5.5 / 5.4 / 5.3 Ecosystem Releases, Nov 2026)](https://ocaml.org/changelog)
- [OCaml Discuss — OCaml 5.4.0 Released (Oct 9, 2025)](https://discuss.ocaml.org/t/ocaml-5-4-0-released/17365)
- [OCaml Discuss — First Beta Release of OCaml 5.5.0 & `type t = external` PR #13712 (Apr–Jul 2026)](https://discuss.ocaml.org/t/first-beta-release-of-ocaml-5-5-0/18006)
- [Tarides — OxCaml Explained: Jane Street's OCaml Extensions (Jul 2025, updated Dec 2026)](https://tarides.com/blog/2025-07-09-introducing-jane-street-s-oxcaml-branch/)
- [Anil Madhavapeddy — Holding an OxCaml Tutorial at ICFP/SPLASH 2025 (Oct 6, 2025)](https://anil.recoil.org/notes/icfp25-oxcaml)
- [Anil Madhavapeddy — My (Very) Fast Zero-Allocation Webserver (`httpz`) Using OxCaml (Feb 1, 2026)](https://anil.recoil.org/notes/oxcaml-httpz)
- [Backstage OCaml — `wasm_of_ocaml` on WASI PR #1831 & `opam 2.6.0-rc` (Jun–Sep 2026)](https://ocaml.org/backstage)
- [MoonBit Blog — Install the Wasm Version of the MoonBit Toolchain (`wasm_of_ocaml` + Node.js 24+ WasmGC, Oct 2025)](https://www.moonbitlang.com/blog/moonbit-wasm-toolchain)
