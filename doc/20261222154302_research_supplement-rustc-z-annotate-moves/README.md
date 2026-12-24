# Research Supplement: `rustc` Unstable Flag `-Z annotate-moves`

- **Batch**: `21513-b542` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I718-I720`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Rust Unstable Book, _Compiler flags: `annotate-moves`_: <https://doc.rust-lang.org/nightly/unstable-book/compiler-flags/annotate-moves.html>
  - Rust Compiler Team Issue #928, _Move annotation for profiling compiler-generated moves and copies_: <https://github.com/rust-lang/compiler-team/issues/928>

## 1. Motivation and Problem Statement

In Rust, value moves and `Copy` assignments often lower to compiler-generated `memcpy` operations (or inline stack copies) that do not correspond to explicit user function calls. When large structs, enums, or futures are moved repeatedly across async state machines or call boundaries, sampling profilers and flamegraphs typically attribute the time to raw `memcpy` or the enclosing function without identifying which type and size caused the copy.

The unstable `-Z annotate-moves` flag instructs `rustc` to emit synthetic debug-information annotations for compiler-generated moves and copies so profilers and stack traces can attribute memory-copy overhead directly to the moved or copied type and its byte size.

## 2. Synthetic Profiling Symbols

When `-Z annotate-moves` is enabled alongside debug information, the compiler attributes qualifying move/copy instructions via synthetic inlined debug frames referencing:

- `core::profiling::compiler_move<T, const SIZE: usize>`
- `core::profiling::compiler_copy<T, const SIZE: usize>`

Crucially, **no actual runtime function calls** are inserted into the generated machine code: the annotations live purely in debug info (such as DWARF inline records), preserving generated instruction semantics while surfacing `<T, SIZE>` in debug-aware profilers (such as `perf`, `samply`, or flamegraph symbolizers).

## 3. CLI Usage and Threshold Controls

The flag accepts boolean toggles as well as size-threshold forms (configured in `rustc_session::options` / `rustc_session::config`):

```sh
# Enable with default size threshold
rustc -Z annotate-moves main.rs

# Explicitly disable (accepts no, off, false)
rustc -Z annotate-moves=false main.rs

# Enable with a custom byte-size threshold via Cargo RUSTFLAGS
RUSTFLAGS="-Z annotate-moves=64" cargo build --release
```

Restricting annotations to moves/copies at or above a byte-size limit avoids bloating debug info with trivial register-sized scalar copies while highlighting expensive large-value copies.

## 4. Engineering Takeaways

1. **Zero Call Overhead**: Because annotations are emitted as synthetic debug-info frames rather than real calls, profiling builds remain representative of optimized codegen.
2. **Debug Info Requirement**: Profilers rely on emitted debug info (for example, `debug = true` or line-tables/full DWARF) to resolve the synthetic `compiler_move` and `compiler_copy` frames.
3. **High-Leverage Targets**: Particularly useful when diagnosing stack-frame inflation in `async fn` futures, large `enum` variants, or hot-loop `Copy` types where `Box`ing or passing by reference eliminates hidden `memcpy` traffic.
