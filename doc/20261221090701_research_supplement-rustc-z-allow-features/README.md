# Research Supplement: `rustc` / Cargo `-Z allow-features` Flag

- **Track / Slice**: Track I (I640-I642)
- **Batch**: `21513-b484` (`code-producer-seat`)
- **Base Commit**: `8526ff8eaa0512d7a334aac0209e6070480c1c89`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Unstable Book, _`allow-features`_ ([doc.rust-lang.org/beta/unstable-book/compiler-flags/allow-features.html](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/allow-features.html)); The Cargo Book, _Unstable Features (`-Z allow-features`)_ ([doc.rust-lang.org/cargo/reference/unstable.html](https://doc.rust-lang.org/cargo/reference/unstable.html))

## 1. Purpose and Stability Status

`-Z allow-features` is a **perma-unstable** compiler and Cargo flag (with no stabilization tracking issue) that restricts which unstable `#![feature(...)]` gates and unstable Cargo features may be used during a build.

When a project must run a nightly toolchain (for example, to use a single targeted nightly feature, sanitizer, or compiler diagnostic), `-Z allow-features` prevents accidental sprawl of additional unstable features across the workspace or dependency graph.

## 2. Syntax and Enforcement Semantics

| Invocation                                                | Behavior                                                                                                                                                                                                                                       |
| --------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `rustc -Z allow-features=feat_a,feat_b`                   | Comma-separated allowlist (e.g., `-Z allow-features=ffi_pure,f16`). Any listed feature is permitted; any `#![feature(...)]` not in the list fails compilation with **`error[E0725]: the feature ... is not in the list of allowed features`**. |
| `rustc -Z allow-features=` (or `cargo -Zallow-features=`) | Empty allowlist: **disallows all unstable features** on a nightly toolchain, effectively enforcing stable-only language/library surfaces while still permitting nightly tooling workflows.                                                     |
| `cargo -Zallow-features=feat_a,feat_b`                    | Restricts both `cargo-features = [...]` entries in `Cargo.toml` and propagates the allowlist downward to invoked Rust tools (`rustc`, `rustdoc`).                                                                                              |

## 3. Interaction with `RUSTC_BOOTSTRAP` and `.cargo/config.toml`

1. **Cargo config equivalence**: Like other Cargo `-Z` flags, `allow-features` can be configured in `.cargo/config.toml` under `[unstable]` (e.g., `allow-features = ["build-std"]`) when invoking nightly Cargo.
2. **Containment vs. `RUSTC_BOOTSTRAP`**: While `RUSTC_BOOTSTRAP=1` unlocks nightly behavior on stable `rustc` (intended for compiler bootstrapping and discouraged for application builds), `-Z allow-features` constrains nightly toolchains explicitly so CI jobs cannot silently pick up unapproved unstable APIs.
3. **Downstream tool propagation**: Passing `-Zallow-features=` at the `cargo` level guarantees both `rustc` and `rustdoc` inherit the same restriction without needing duplicated `RUSTFLAGS` and `RUSTDOCFLAGS` overrides.

## 4. Practical Guidance for Rust Workspaces in `developing-today/code`

- **Pin nightly + allowlist together**: Whenever a crate or CI lane requires `+nightly` for a specific experiment or sanitizer, pair a dated `rust-toolchain.toml` with `-Z allow-features=<exact-list>` so new unstable features cannot creep into code reviews unnoticed.
- **Keep the allowlist minimal**: Audit and remove feature names as soon as they stabilize in upstream Rust so the workspace converges back toward stable toolchains cleanly.
