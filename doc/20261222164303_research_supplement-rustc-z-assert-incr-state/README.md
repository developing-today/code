# Research Supplement: `rustc` Unstable Flag `-Z assert-incr-state`

- **Batch**: `21513-b544` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I721-I723`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Rust Unstable Book, _Compiler flags: `assert-incr-state`_: <https://public-docs.ferrocene.dev/main//unstable-book/compiler-flags/assert-incr-state.html>
  - `rustc_session::config` Source Reference (`-Z assert-incr-state`): <https://doc.rust-lang.org/beta/nightly-rustc/src/rustc_session/config.rs.html>

## 1. Purpose and Stability Status

The `-Z assert-incr-state` flag is an internal nightly `rustc` debugging/testing flag (carrying no public stabilization tracking issue) that asserts whether the incremental compilation dependency-graph cache was successfully loaded or not loaded at the start of a compilation session.

When incremental compilation (`-C incremental=<dir>`) fails to load a prior session directory -- for example due to a corrupted cache, incompatible compiler/fingerprint version, or missing session metadata -- `rustc` normally falls back silently to a fresh non-incremental rebuild. While safe for end users, silent fallback can mask incremental-cache regressions in compiler test suites or build-system harnesses.

## 2. Accepted Values and Semantics

`-Z assert-incr-state=<val>` takes one of two explicit state assertions:

- **`-Z assert-incr-state=loaded`**: Fails the compilation if `rustc` did **not** load an existing incremental compilation cache (verifying that a warm rebuild actually reused prior session state).
- **`-Z assert-incr-state=not-loaded`**: Fails the compilation if `rustc` **did** load an existing incremental cache (verifying clean-start or intentional cache-invalidation behavior).

Example usage with a persistent incremental directory:

```sh
# First build: assert no prior incremental cache is loaded
rustc -C incremental=./incr-cache -Z assert-incr-state=not-loaded src/lib.rs

# Second build: assert the prior incremental cache is successfully loaded
rustc -C incremental=./incr-cache -Z assert-incr-state=loaded src/lib.rs
```

## 3. Practical Use Cases

1. **Compiler Incremental Tests (`tests/incremental/`)**: Guarantees that multi-revision `rustc` tests actually exercise incremental dep-graph replay rather than silently degenerating into full recompilations.
2. **CI / Build-Cache Verification**: Useful in nightly diagnostic runs to confirm that a remote or local incremental cache directory is being picked up by `rustc` instead of silently invalidated on every invocation.
