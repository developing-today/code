# Research Supplement: `rustc -Z dump-mir-dir` -- MIR Dump Output Directory

- **Batch**: `21513-b472` (`code-producer-seat`, Track I, cells `I625-I627`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Rust Unstable Book, _`dump_mir_dir`_ (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/dump-mir-dir.html`)
  - Nightly `rustc_session` Source (`options.rs`), `dump_mir_dir` option definition (`https://doc.rust-lang.org/beta/nightly-rustc/src/rustc_session/options.rs.html`)
- **Supporting Reference**: The Rust Unstable Book, _`dump_mir`_ (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/dump-mir.html`)

## 1. Overview and Stability Status

`-Z dump-mir-dir=<DIR>` is an unstable, internal `rustc` debugging flag (marked `[UNTRACKED]` in `rustc_session::options` with no stabilization tracking issue) that controls the filesystem directory into which Mid-level Intermediate Representation (MIR) dump files are written when MIR dumping is enabled via `-Z dump-mir=<FILTER>`.

- **Default value**: `"mir_dump"` (relative to the compiler's current working directory).
- **Type**: String path (`parse_string`), passed as `-Z dump-mir-dir=<path>`.
- **Nightly-only**: Requires a nightly `rustc` toolchain (or `RUSTC_BOOTSTRAP=1` in internal compiler/build tooling); not intended for stable user-facing builds.

## 2. Interaction with `-Z dump-mir` Workflows

When diagnosing MIR lowering, borrow-checker input, or MIR optimization passes (for example `-Z dump-mir=all` or `-Z dump-mir=my_fn`), `rustc` emits per-function, per-pass `.mir` files into the dump directory:

1. **Workspace isolation**: Without `-Z dump-mir-dir`, `rustc` writes into `./mir_dump`, which pollutes the repository root or causes concurrent `cargo` / multi-crate invocations to collide in the same directory.
2. **Deterministic artifact capture**: Passing `-Z dump-mir-dir=/tmp/mir-run-a` vs. `-Z dump-mir-dir=/tmp/mir-run-b` lets compiler engineers and CI bisection scripts capture side-by-side MIR dumps across compiler flags (e.g., comparing `-Z mir-opt-level=0` against `-Z mir-opt-level=2`) and diff them cleanly.
3. **Subdirectory creation**: Because `-Z dump-mir=all` can generate thousands of files on large crates, pointing `-Z dump-mir-dir` to a dedicated temporary or build-artifact directory keeps `git status` clean and simplifies cleanup.

## 3. Relevance to Compiler Tooling and Build Specs

For Rust toolchain automation and diagnostic harnesses (`developing-today/code`):

- Always pair `-Z dump-mir=<filter>` with an explicit `-Z dump-mir-dir=<isolated_dir>` so diagnostic runs never leave untracked `mir_dump/` directories inside the source tree.
- Treat `-Z dump-mir-dir` as an untracked nightly-only flag: gate invocations behind nightly toolchain detection rather than assuming stable `rustc` support.
