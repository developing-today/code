# `rustc` Unstable Flag: `-Z write-long-types-to-disk`

## Scope and Context

- **Batch / Track**: `21513-b574` / Track I (`I760-I762`)
- **CLI Flag Reference**: [rust-lang/rust#142646](https://github.com/rust-lang/rust/issues/142646)
- **Compiler UI Test Usage**: [tests/ui/traits/on_unimplemented_long_types.rs (1.86.0)](https://rust.googlesource.com/rust-lang/rust/+/refs/tags/1.86.0/tests/ui/traits/on_unimplemented_long_types.rs) and [rust-lang/rust#158219](https://github.com/rust-lang/rust/issues/158219)

## Purpose and Behavior

The nightly-only flag `-Z write-long-types-to-disk=<val>` (`yes` or `no`) controls whether `rustc` writes excessively long type names generated during error reporting to separate files on disk (`*.long-type-<hash>.txt`) instead of printing the entire expanded type inline inside terminal diagnostics.

- **When enabled (`=yes`)**: Keeps stderr diagnostics readable when deeply nested generic or iterator/future types fail trait bounds (for example, `#[diagnostic::on_unimplemented]` errors combined with `--diagnostic-width=60`), emitting a note pointing to the generated `.long-type-*.txt` file.
- **When disabled (`=no`)**: Forces `rustc` to keep type names inline and avoid creating sidecar diagnostic files in the build directory.

## Testing and Automation Considerations

- **Deterministic UI Tests**: In `rustc`'s own test suite, tests exercising disk offloading normalize the output path (e.g., mapping `'$TEST_BUILD_DIR/.*\.long-type-\d+.txt'` to a stable placeholder) so stderr snapshots remain reproducible across runs.
- **CI / Harness Invocations**: Automated harnesses that capture stderr without wanting stray `.long-type-*.txt` files in scratch directories commonly pass `-Z write-long-types-to-disk=no` alongside `-Z ui-testing` and `-Z deduplicate-diagnostics=no`.
- **Nightly Scope**: As a `-Z` unstable flag, `-Z write-long-types-to-disk` requires a nightly toolchain and may change before stabilization.
