# Research Supplement: `rustc -Z dump-mir` (MIR Debugging)

- **Batch**: `21513-b364` (`code-producer-seat`)
- **Track / Cells**: Track I (`I481`-`I483`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Rust Compiler Development Guide, _MIR Debugging_ -- https://rustc-dev-guide.rust-lang.org/mir/debugging.html

## 1. Filter Syntax (`-Z dump-mir=F`) and `mir_dump/` Output Structure (I481)

`-Z dump-mir=<filter>` is a nightly-only `rustc` diagnostic flag that dumps textual Mid-level Intermediate Representation (MIR) for matching functions before and after MIR passes into a `mir_dump/` directory (configurable via `-Z dump-mir-dir`):

- **Filter Expressions**:
  - `-Z dump-mir=all`: Dumps every function across every MIR pass.
  - `-Z dump-mir=foo`: Substring match dumping any function or pass name matching `foo` (both `.before.mir` and `.after.mir`).
  - Boolean composition with `&` (AND) and `|` (OR): e.g., `-Z dump-mir='main & CleanEndRegions | main & NoLandingPads'` narrows dumps to specific `(function, pass)` pairs to avoid hundreds of files.
- **Dump Filename Convention**: Files follow `<crate>.<def_path>.<pass_num>-<sub_num>.<PassName>.<before|after>.mir` (e.g., `rustc.main.000-000.CleanEndRegions.after.mir`, with promoted constants emitted under `main-promoted[0]`).

## 2. Companion Graphviz, Dataflow, and Borrow-Checker Visualizations (I482)

`-Z dump-mir` pairs with companion `-Z` flags for structural and dataflow inspection:

- **`-Z dump-mir-graphviz`** (or `-Z dump-mir-graphviz=yes`): Emits `.dot` control-flow graph (CFG) files alongside `.mir` dumps; when debugging borrow checking, also outputs Graphviz files for region outlives constraint graphs and their strongly connected components (SCCs).
- **`-Z dump-mir-dataflow`**: Emits `.dot` CFG visualizations annotated with the dataflow analysis state at each program point (used to debug liveness, move initialization, and drop elaboration).
- **`-Z unpretty=mir-cfg`**: Generates a single Graphviz MIR CFG diagram for the entire crate to stdout without creating `mir_dump/`.
- **Compiletest Integration**: `rustc`'s `mir-opt` test suite uses `// EMIT_MIR <path>` (and `// EMIT_MIR <path>.dot` with `-Z dump-mir-graphviz`) to snapshot-test MIR pass transformations deterministically.

## 3. Spec-Gen Invariants and Test Targets (I483)

- **MIR Dump CLI & Filter Test Targets**:
  1. Verify `rustc -Z dump-mir='main & CleanEndRegions'` emits only matching `CleanEndRegions` `.before.mir`/`.after.mir` files for `main` inside `mir_dump/` rather than dumping unrelated passes.
  2. Verify `rustc -Z dump-mir=main -Z dump-mir-graphviz` produces paired `.dot` CFG files in `mir_dump/` with valid Graphviz syntax.
  3. Verify `rustc -Z dump-mir=all` fails on a stable toolchain without `RUSTC_BOOTSTRAP=1` with the standard unstable `-Z` flag diagnostic.
  4. Verify promoted constant bodies inside `main` are emitted as separate `main-promoted[<idx>]` dump files distinct from the enclosing function body.
- **Primary Source**: Rust Compiler Development Guide, _MIR Debugging_ -- https://rustc-dev-guide.rust-lang.org/mir/debugging.html
