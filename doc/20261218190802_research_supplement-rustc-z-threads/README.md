# Research Supplement: `rustc` Unstable Flag `-Z threads`

- **Batch**: `21513-b360` (`code-producer-seat`)
- **Track / Cells**: Track I (`I475`-`I477`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Unstable Book, _threads_ -- https://doc.rust-lang.org/beta/unstable-book/compiler-flags/threads.html

## 1. Parallel Frontend Execution Model (`-Z threads=<N>`) (I475)

Historically, `rustc` ran its frontend phases (parsing, macro expansion, name resolution, type checking, borrow checking, MIR construction/optimization) single-threaded while only parallelizing LLVM codegen across `-C codegen-units`. The unstable flag **`-Z threads=<N>`** enables Rayon-based multi-threaded execution inside the `rustc` frontend itself:

- **Flag Values**:
  - `-Z threads=1` (default): Single-threaded frontend execution.
  - `-Z threads=<N>` (`N > 1`): Spawns a thread pool of `N` worker threads for parallelizable frontend queries (such as per-item typeck, borrowck, MIR optimizations, and monomorphization collection).
  - `-Z threads=0`: Automatically uses the number of available logical CPU cores (`std::thread::available_parallelism()`).
- **Relationship to Cargo `-j` and `-C codegen-units`**:
  - Cargo `-j` parallelizes across _different crates_ in the dependency graph; `-Z threads` parallelizes _within a single large crate_ (particularly beneficial for monolithic leaf crates or incremental rebuilds where crate-level parallelism is 1).
  - Oversubscription caveat: Running `cargo build -j 16` with `RUSTFLAGS="-Z threads=8"` can spawn up to `16 * 8` threads simultaneously, increasing memory footprint and context-switching overhead unless bounded.

## 2. Determinism, Diagnostics Ordering, and Query-System Synchronization (I476)

- **Deterministic Artifacts**: Parallel frontend execution is designed to produce **bit-identical** metadata and codegen units compared to `-Z threads=1`; any non-deterministic output or nondeterministic ICE under `-Z threads=N` is considered a compiler bug.
- **Query Cycle Detection & Locking**: Because `rustc`'s query system is demand-driven and memoized, parallel workers synchronize on in-progress query shards (blocking or stealing work via Rayon) while preserving deadlock-free cycle detection across threads.
- **Memory & Diagnostic Trade-Offs**: Peak RSS increases modestly with thread count due to per-thread arenas/caches, and diagnostic emission order is buffered/sorted so error output remains stable across runs.

## 3. Validation and Spec-Gen Invariants (I477)

- **Nightly / Parallel-Compiler Requirement**: Requires a `rustc` build compiled with parallel compiler support enabled (standard on modern Rust nightly toolchains).
- **Compiler & CLI Test Targets**:
  1. Verify compiling a multi-module crate with `-Z threads=1` and `-Z threads=4` produces identical exit status and equivalent diagnostic sets.
  2. Verify `-Z threads=0` succeeds cleanly by resolving available logical CPUs rather than failing with a zero-thread panic.
  3. Verify invalid values (`-Z threads=abc` or negative numbers) fail CLI parsing with a clear option error.
  4. Verify combining `-Z threads=4` with `-C incremental=<dir>` completes cleanly across cold and warm incremental rebuilds without query-cache corruption.
- **Primary Source**: The Rust Unstable Book, _threads_ -- https://doc.rust-lang.org/beta/unstable-book/compiler-flags/threads.html
  - Cargo `-j` parallelizes across _different crates_ in the dependency graph; `-Z threads` parallelizes _within a single large crate_ (particularly beneficial for monolithic leaf crates or incremental rebuilds where crate-level parallelism is 1).
