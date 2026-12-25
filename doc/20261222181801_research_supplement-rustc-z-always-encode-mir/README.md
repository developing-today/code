# Research Supplement: `rustc -Z always-encode-mir` Unstable Compiler Flag

- **Programme**: `developing-today/code #20785` / `#21513` (`Refs #18437`)
- **Track / Items**: Track I (`I724-I726`)
- **Batch**: `21513-b547` (`code-producer-seat`)
- **Primary Sources**:
  - The Rust Unstable Book, `always_encode_mir`: https://dev-doc.rust-lang.org/unstable-book/compiler-flags/always-encode-mir.html
  - Rust `-Zhelp` unstable options reference (`rust-lang/rust #142646`): https://github.com/rust-lang/rust/issues/142646

## 1. Flag Definition and Stability Posture (I724)

The unstable `rustc` flag **`-Z always-encode-mir=val`** (boolean, default: `no`) instructs the Rust compiler to serialize the Mid-level Intermediate Representation (MIR) of **all** functions in the compiled crate into the crate's metadata (`.rmeta` / `.rlib`), rather than restricting MIR emission to items that require cross-crate instantiation or compile-time evaluation.

- **Internal Compiler Status**: The Rust Unstable Book explicitly notes that `always_encode_mir` has **no tracking issue** and is therefore internal to the compiler rather than intended for stabilization or general production reliance.
- **Invocation**: Requires a nightly compiler (or `RUSTC_BOOTSTRAP`) via `rustc -Z always-encode-mir=yes` (or `RUSTFLAGS="-Z always-encode-mir=yes"` in Cargo invocations).

## 2. Default MIR Encoding vs. Forced Encoding (I725)

Under default settings (`-Z always-encode-mir=no`), `rustc` minimizes crate metadata size and compilation overhead by encoding optimized MIR into crate metadata selectively (for example, generic functions, `#[inline]` / `#[inline(always)]` functions, `const fn` items, and trait default methods that downstream crates must monomorphize or evaluate). Non-generic, non-inlined concrete functions are compiled directly to object code in their defining crate without exporting their MIR bodies.

When `-Z always-encode-mir=yes` is enabled:

- Every function body in the crate has its MIR encoded into crate metadata alongside type signatures and symbol tables.
- Downstream compiler passes, custom `rustc_driver` static analyzers, and MIR interpreters (such as Miri workflows executing across dependency boundaries) can inspect or interpret concrete function bodies from precompiled dependency `.rlib` artifacts without re-parsing upstream source code.

## 3. Build Overhead and Operational Trade-Offs (I726)

| Dimension                    | Default (`always-encode-mir=no`)                   | Forced (`always-encode-mir=yes`)                         |
| ---------------------------- | -------------------------------------------------- | -------------------------------------------------------- |
| `.rlib` / `.rmeta` Footprint | Compact; only cross-crate instantiable MIR emitted | Significantly larger due to full-crate MIR serialization |
| Compilation Speed            | Faster metadata encoding and disk I/O              | Extra serialization and deserialization cost per crate   |
| Cross-Crate MIR Availability | Partial (generics, `#[inline]`, `const`)           | Complete across all functions in the crate               |
| Stability Guarantee          | Standard `rustc` behavior                          | Nightly-only internal flag; no tracking issue            |

## 4. Engineering Takeaways for Compiler Tooling Specs

- **Scope Strictly to Analysis/Verification Profiles**: Never enable `-Z always-encode-mir=yes` in default release or CI build profiles; confine it to dedicated MIR-interpreter, formal-verification, or `rustc_driver` analysis jobs.
- **Expect Artifact Growth**: Size build caches and artifact retention limits accordingly when compiling workspace dependency graphs with full MIR encoding enabled.
- **Pin Toolchain Versions**: Because the flag has no stabilization tracking issue, toolchains invoking `-Z always-encode-mir` should pin an explicit nightly date and gate flag usage behind a feature-detection check.
