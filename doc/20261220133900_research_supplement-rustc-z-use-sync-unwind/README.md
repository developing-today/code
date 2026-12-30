# Research Supplement: `rustc -Z use-sync-unwind` Compiler Flag

- **Batch**: `21513-b445` (`offset-producer-seat`)
- **Cells**: `I589-I591` (Track I -- `rustc` Unstable Compiler Flags)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [The Rust Unstable Book: `use_sync_unwind`](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/use-sync-unwind.html)
  - [`rustc_codegen_llvm/src/attributes.rs`](https://github.com/rust-lang/rust/blob/master/compiler/rustc_codegen_llvm/src/attributes.rs)

## 1. Purpose and Default Behavior

`-Z use-sync-unwind=<bool>` (documented under `use_sync_unwind` in the Rust Unstable Book) instructs `rustc`'s codegen backend to emit **synchronous unwind tables** (`sync` `uwtable` attribute) instead of **asynchronous unwind tables** (`async`, the default: `default: no`).

## 2. Sync vs Async Unwind Table Trade-Off

- **Asynchronous Unwind Tables (Default)**: Record precise stack-frame unwind metadata at every instruction boundary, enabling reliable stack unwinding and profiling even from asynchronous signals or hardware traps, at the cost of larger unwind table metadata (`.eh_frame`) and slightly tighter codegen constraints.
- **Synchronous Unwind Tables (`-Z use-sync-unwind=yes`)**: Restrict unwind metadata to synchronous unwind points (such as function calls that may unwind), reducing unwind-table metadata overhead when asynchronous signal-driven unwinding is not required.

## 3. Stability Contract

- **No Tracking Issue**: The Rust Unstable Book notes that `use_sync_unwind` has no tracking issue and is intended as a compiler-internal flag rather than a stabilized user-facing option.

## 4. Verification & Design Takeaways for Spec-Gen

- Keep `-Z use-sync-unwind` restricted to nightly benchmarking or binary-size experiments; production builds relying on `perf`/DWARF asynchronous sampling or signal-based backtraces should retain the default asynchronous unwind tables.
