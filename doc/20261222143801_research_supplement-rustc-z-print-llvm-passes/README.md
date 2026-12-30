# Research Supplement: `rustc -Z print-llvm-passes`

- **Batch**: `21513-b540` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I715-I717`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Rust Unstable Book, _`print-llvm-passes`_: <https://doc.rust-lang.org/beta/unstable-book/compiler-flags/print-llvm-passes.html>
  - `rustc_session::options` reference: <https://doc.rust-lang.org/beta/nightly-rustc/src/rustc_session/options.rs.html>

## 1. Purpose and Behavior

`-Z print-llvm-passes` is a nightly `rustc` debugging flag that instructs the LLVM codegen backend to print the exact sequence of LLVM IR optimization and analysis passes configured for compilation. Unlike `-Z time-llvm-passes` (which reports aggregate timing per pass after execution), `-Z print-llvm-passes` exposes the pass pipeline structure itself, making it straightforward to verify which passes run at `-C opt-level=0/1/2/3/s/z`, under ThinLTO vs. FatLTO, or when custom `-C llvm-args` / sanitizer instrumentation flags are active.

## 2. Invocation Patterns

Invoke directly with nightly `rustc` or through `cargo rustc`:

```bash
rustc +nightly -O -Z print-llvm-passes src/lib.rs
cargo +nightly rustc --release -- -Z print-llvm-passes
```

For clean single-unit inspection (avoiding interleaved output from parallel codegen units):

```bash
cargo +nightly rustc --release -- -C codegen-units=1 -Z print-llvm-passes
```

## 3. Diagnostic Use Cases

1. **Verifying Optimization Pipeline Changes Across Toolchain Upgrades**: Diffing the printed pass list between two nightly/stable LLVM versions quickly reveals newly enabled, reordered, or removed LLVM passes when investigating binary-size or throughput shifts.
2. **Confirming Sanitizer and Instrumentation Passes**: When combining `-Z sanitizer=...` or `-C profile-generate` with release optimizations, `-Z print-llvm-passes` confirms exact pass placement relative to inlining and vectorization.
3. **Pairing with Timing and IR Dumps**: Combine `-Z print-llvm-passes` with `-Z time-llvm-passes` to tie compile-time bottlenecks to specific pipeline stages, and with `--emit=llvm-ir` to inspect the IR produced by those stages.

## 4. Operational Caveats

- Requires a nightly toolchain (`-Z` flags are unstable and rejected on stable `rustc` unless `RUSTC_BOOTSTRAP=1` is set).
- Output verbosity scales with the number of codegen units (`-C codegen-units`); pin `-C codegen-units=1` during local bisecting so output is deterministic and easy to diff.
- Do not leave `-Z print-llvm-passes` enabled in CI build profiles, as stderr/stdout pipeline logs bloat build artifacts and can interfere with tools parsing compiler output.

## 5. Primary References

- The Rust Unstable Book, _`print-llvm-passes`_: <https://doc.rust-lang.org/beta/unstable-book/compiler-flags/print-llvm-passes.html>
- `rustc_session` compiler options source: <https://doc.rust-lang.org/beta/nightly-rustc/src/rustc_session/options.rs.html>
