# Research Supplement: `rustc -Z print-type-sizes` -- Type & Future Layout Diagnostics

- **Batch**: `21513-b367` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I484`-`I486`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Cargo Book, _`cargo rustc` (`-Z print-type-sizes`)_ -- https://doc.rust-lang.org/cargo/commands/cargo-rustc.html (see also The Rust Unstable Book, `#[rustc_dump_layout]` -- https://doc.rust-lang.org/beta/unstable-book/language-features/rustc-attrs.html)

## 1. Purpose, Invocation, and Output Structure (I484)

`rustc -Z print-type-sizes` is a nightly-only compiler diagnostic flag that prints the computed byte size, alignment, field offsets, padding, and enum discriminant/variant layouts for every monomorphized concrete type lowered during codegen:

- **Invocation via Cargo**: `RUSTFLAGS="-Z print-type-sizes" cargo +nightly build` or `cargo +nightly rustc --lib -- -Z print-type-sizes` (note that `cargo rustc` applies the flag only to the target crate, whereas `RUSTFLAGS` covers all workspace and dependency crates).
- **Reported Layout Breakdown**:
  - Total `size` (bytes) and `align` (bytes) for each ADT (`struct`, `enum`, coroutine/`async fn` state machine, closure).
  - Explicit `padding` lines exposing wasted alignment gaps between fields and trailing end padding.
  - Per-variant breakdown for `enum` and `async fn` futures, identifying the largest variant and whether niche optimization eliminated an explicit discriminant.

## 2. Diagnosing Oversized Futures and Enum Skew (I485)

- **Unnameable `async` State Machines**: Because `async fn` and `async {}` blocks synthesize anonymous coroutine types whose sizes cannot easily be checked by name with `size_of::<T>()`, `-Z print-type-sizes` is the primary tool for pinpointing which local variable held across an `.await` point inflates a future's stack footprint.
- **Targeted Alternatives**:
  - For stable CI regression guards on named types, pair layout audits with compile-time assertions such as `const _: () = assert!(core::mem::size_of::<MyType>() <= 64);`.
  - For single-type nightly inspection without full-crate verbosity, `#[rustc_dump_layout(backend_repr, align, debug)]` emits the layout of one annotated type (or TAIT) as a compiler diagnostic.

## 3. Spec-Gen Invariants and Test Targets (I486)

- **Layout Regression & Diagnostic Test Targets**:
  1. Verify `cargo +nightly rustc --lib -- -Z print-type-sizes` exits `0` and emits `print-type-size type:` lines sorted by descending byte size.
  2. Verify boxing an oversized enum variant or large `async` sub-future measurably reduces the reported top-level type size and eliminates variant skew.
  3. Verify stable `const` assertions (`size_of::<T>()`) lock critical hot-path structs against accidental field-order or niche-loss regressions across toolchain upgrades.
  4. Verify `#[repr(C)]` types preserve declared field ordering (reflecting explicit padding) while default `#[repr(Rust)]` structs reorder fields to minimize total size.
- **Primary Source**: The Cargo Book, *`cargo rustc` (`-Z print-type-sizes`)* -- https://doc.rust-lang.org/cargo/commands/cargo-rustc.html (see also The Rust Unstable Book, `#[rustc_dump_layout]` -- https://doc.rust-lang.org/beta/unstable-book/language-features/rustc-attrs.html)
