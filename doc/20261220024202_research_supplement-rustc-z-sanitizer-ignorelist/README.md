# Research Supplement: rustc -Z sanitizer-ignorelist

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b423` / Track I / `I559-I561`
- Primary Source: https://doc.rust-lang.org/unstable-book/compiler-flags/sanitizer-ignorelist.html
- Compiler Options Reference: https://doc.rust-lang.org/beta/nightly-rustc/src/rustc_session/options.rs.html

## Overview

The unstable compiler flag `-Z sanitizer-ignorelist` (internal option
`sanitizer_ignorelist: Vec<String>` in `rustc_session::options`, parsed via
`parse_list` and marked `[TRACKED]`) supplies a list of file paths containing
sanitizer ignorelist rules to `rustc` when compiling with LLVM sanitizers. The
Rust Unstable Book notes that the feature has no public tracking issue and is
primarily internal to the compiler toolchain.

## Option Semantics and Tracking

- **Option type**: `Vec<String>` parsed with `parse_list`, allowing multiple
  ignorelist file paths to be passed to the compiler session.
- **Incremental / cache tracking**: Marked `[TRACKED]` in `rustc_session`,
  meaning changes to the configured ignorelist flag values invalidate cached
  compilation artifacts that depend on sanitizer instrumentation settings.
- **Role in sanitizer builds**: Ignorelist files follow Clang/LLVM special-case
  list conventions to suppress instrumentation for specific functions, source
  files, or global symbols during AddressSanitizer, MemorySanitizer,
  ThreadSanitizer, or UndefinedBehaviorSanitizer runs.

## Spec-Gen Takeaways

- Treat `-Z sanitizer-ignorelist` as a nightly/internal compiler flag without a
  stability guarantee; isolate it to dedicated sanitizer CI profiles rather
  than default release or stable build matrices.
- Because the flag is `[TRACKED]`, include ignorelist file paths (and file
  content hashes in build-system wrappers) in build-cache keys to avoid stale
  uninstrumented objects.
