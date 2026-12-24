# Rust Compiler Unstable Flag: `-Z force-unstable-if-unmarked`

- **Track / Cells**: Track I (`I790-I792`)
- **Batch**: `21513-b597` (`code-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [The Rust Unstable Book -- force-unstable-if-unmarked](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/force-unstable-if-unmarked.html)

## 1. Purpose and Origin

`-Z force-unstable-if-unmarked` is an unstable `rustc` flag designed for building the Rust compiler itself (`rustc_*` crates) and standard-library sysroot dependencies (`std`, `core`, `alloc`, and their vendored Cargo dependencies such as `libc`, `compiler_builtins`, or `hashbrown`).

When passed to `rustc`, if the crate being compiled does **not** carry explicit `#![staged_api]` stability attributes (`#[stable]` / `#[unstable]`), the compiler automatically marks the entire crate's metadata as **unstable** under the `rustc_private` feature gate (equivalent to attaching `#![unstable(feature = "rustc_private", issue = "none")]` at the crate root).

## 2. Mechanism and Stability Enforcement

1. **Unmarked crates**: Any third-party or internal crate built with `-Z force-unstable-if-unmarked` without `#![staged_api]` is tagged in its `.rmeta` / `.rlib` metadata as requiring `#![feature(rustc_private)]` to import.
2. **Already-marked crates**: Crates that explicitly opt into `#![staged_api]` (such as `core`, `alloc`, and `std`) retain their fine-grained item-level `#[stable]` and `#[unstable]` annotations; `-Z force-unstable-if-unmarked` leaves them untouched.
3. **Downstream user protection**: Because `rustc` ships its own compiled dependencies in the toolchain sysroot, forcing unmarked sysroot crates to `rustc_private` prevents ordinary stable Rust users from accidentally linking against internal compiler/sysroot copies of crates like `libc` or `rustc_driver` via `extern crate` without explicitly opting into nightly `#![feature(rustc_private)]`.

## 3. Interaction with `RUSTC_BOOTSTRAP` and Custom Sysroots

- **Nightly / bootstrap requirement**: Like all `-Z` flags, `-Z force-unstable-if-unmarked` requires a nightly toolchain or `RUSTC_BOOTSTRAP=1` (which `x.py` / `bootstrap` sets when building `rustc` and `std`).
- **Custom `-Z build-std` and sysroot builds**: When compiling custom standard libraries or `rustc_private` tools (like `clippy`, `miri`, or custom `rustc_driver` lints), Cargo/bootstrap passes `-Z force-unstable-if-unmarked` to sysroot dependencies so the resulting sysroot mirrors official toolchain stability boundaries.
- **Diagnostic behavior**: Importing a crate compiled with `-Z force-unstable-if-unmarked` from a normal crate fails with `error[E0658]: use of unstable library feature 'rustc_private': this crate is being loaded from the sysroot, an unstable location`.

## 4. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary Rust Unstable Book URL resolves (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/force-unstable-if-unmarked.html`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.
