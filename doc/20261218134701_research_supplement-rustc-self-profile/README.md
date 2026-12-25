# Research Supplement: `rustc -Z self-profile` and `-Z self-profile-events`

- **Batch**: `21513-b349` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I460`-`I462`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Unstable Book, _`self-profile`_ -- https://doc.rust-lang.org/beta/unstable-book/compiler-flags/self-profile.html

## 1. Compiler Query-System Profiling Architecture (I460)

`-Z self-profile` instruments `rustc`'s internal query system, macro expansion, borrow checking, monomorphization, and LLVM codegen passes, writing a compact binary event stream (`<crate_name>-<pid>.mm_profdata`) via the `measureme` profiling library.

- **Invocation**:
  - `-Z self-profile`: Writes `.mm_profdata` files into the current working directory.
  - `-Z self-profile=<dir>`: Writes `.mm_profdata` files into `<dir>` (created if absent or required to exist depending on toolchain version).
- **Single-File Binary Format**: Modern `measureme` merges string tables, event records, and metadata into a single `.mm_profdata` file per `rustc` invocation (preventing collisions across parallel Cargo crate builds via `-<pid>` suffixing).
- **Post-Processing Ecosystem (`rust-lang/measureme`)**:
  - `summarize summarize <file.mm_profdata>`: Aggregates self-time, total-time, invocation counts, and cache-hit ratios per query/activity.
  - `summarize diff <before> <after>`: Computes per-query regression deltas between two compiler runs.
  - `flamegraph <file.mm_profdata>` / `crox <file.mm_profdata>`: Generates SVG flamegraphs or Chrome Trace Event JSON (`chrome://tracing` / Perfetto).

## 2. Event Filtering via `-Z self-profile-events` (I461)

Recording every compiler query and argument can bloat trace files and perturb wall-clock timings. `-Z self-profile-events=<comma-separated-list>` controls which event classes are emitted:

- **`default`**: Balanced preset enabling `generic-activity`, `query-provider`, `query-cache-hit`, `query-blocked`, and `incr-cache-load` without heavy argument strings.
- **`all`**: Enables every event class including query keys, cache-hit counts, and LLVM pass timings.
- **`none`**: Disables all event classes (useful as a baseline reset).
- **Granular Categories**:
  - `generic-activity`: High-level compiler phases (parsing, expansion, LLVM LTO, linking).
  - `query-provider`: Execution of query providers when a query misses the in-memory cache.
  - `query-cache-hit` / `query-cache-hit-count`: Cache-hit events or lightweight hit-count summaries.
  - `query-blocked`: Threads waiting on another worker thread computing the same query (parallel `rustc`).
  - `incr-cache-load` / `incr-result-hashing`: Incremental compilation disk deserialization and fingerprint hashing.
  - `query-keys` / `function-args` / `args`: Attaches formatted query keys (e.g., `DefId` / symbol names) to events for pinpointing slow functions or trait obligations.
  - `llvm`: Captures individual LLVM optimization and codegen passes.

## 3. Operational Caveats and Spec-Gen Invariants (I462)

- **Observer Overhead**: Enabling `args` or `query-cache-hit` on large crates can inflate `.mm_profdata` size by orders of magnitude and skew microsecond-level timings; `default` (or `default,args` on targeted crates via `cargo rustc`) is preferred for accurate wall-clock baselines.
- **Nightly-Only Unstable Flags**: Both `-Z self-profile` and `-Z self-profile-events` require a nightly toolchain (or `RUSTC_BOOTSTRAP=1`).
- **CLI & Artifact Test Targets**:
  1. Verify `-Z self-profile=<dir>` emits a valid `.mm_profdata` file named `<crate>-<pid>.mm_profdata` inside `<dir>`.
  2. Verify unknown event names passed to `-Z self-profile-events=invalid_event` fail CLI option validation with a diagnostic error.
  3. Verify `-Z self-profile-events=none` produces a minimal/empty event stream without crashing.
  4. Verify `-Z self-profile-events=default,args` includes query key strings in the recorded event stream.
- **Primary Source**: The Rust Unstable Book, _`self-profile`_ -- https://doc.rust-lang.org/beta/unstable-book/compiler-flags/self-profile.html
