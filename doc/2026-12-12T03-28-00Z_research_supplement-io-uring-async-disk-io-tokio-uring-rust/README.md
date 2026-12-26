# Track D Supplement (D55-D57): Linux io_uring, Async Disk I/O & tokio-uring in Rust

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Performance, Concurrency & Systems Runtime) -- `D55`, `D56`, `D57`
- **Created**: 2026-12-12T03:28:00Z

## 1. Scope & Motivation

Traditional POSIX `epoll`/`kqueue` readiness APIs do not provide true asynchronous
regular-file I/O on Linux, forcing standard Tokio `tokio::fs` operations onto a
blocking thread pool (`spawn_blocking`). For write-ahead logs, content-addressed blob
stores, and local index scans in ID, Linux `io_uring` provides a ring-buffer
submission/completion interface that submits disk and socket operations directly to
the kernel without thread-pool hops.

## 2. `tokio-uring` vs. Low-Level `io-uring` in Rust (`D55`)

| Crate             | Abstraction Level                                        | Key Primitives & Requirements                                                                                                                          | Ownership / Threading Model                                                                 |
| ----------------- | -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------- |
| **`tokio-uring`** | High-level async runtime wrapper over Tokio + `io_uring` | `tokio_uring::start`, `File::read_at` / `write_at`, `close().await`; requires **Linux kernel 5.10+**                                                   | Runs a `current-thread` runtime; most resource types are `!Sync`; scale via thread-per-core |
| **`io-uring`**    | Low-level safe/unsafe Linux ring bindings                | `SubmissionQueue`, `CompletionQueue`, `Submitter`, `Probe`, `opcode`; prebuilt bindings for `x86_64`, `aarch64`, `riscv64`, `loongarch64`, `powerpc64` | Caller manages ring lifecycles, SQE submission, and buffer pinning invariants directly      |

Primary references:

- `tokio-uring` crate documentation: https://docs.rs/tokio-uring/latest/tokio_uring/
- `tokio-uring` crate root source: https://docs.rs/tokio-uring/latest/src/tokio_uring/lib.rs.html
- `io-uring` crate documentation: https://docs.rs/io-uring

## 3. Completion-Based Buffer Ownership & Lifecycle Semantics (`D56`)

Because the Linux kernel reads or writes user-space buffers asynchronously until a
completion queue entry (CQE) arrives, Rust's standard borrowed `&mut [u8]` readiness
model (`AsyncRead`/`AsyncWrite`) is unsound on future cancellation:

- **Pass-by-Ownership Buffers**: `tokio-uring` transfers buffer ownership to the kernel
  for the duration of the syscall and returns `(res, buf)` upon completion (e.g.,
  `let (res, buf) = file.read_at(buf, 0).await;`). If the caller drops the future early,
  the runtime retains buffer ownership until the kernel finishes, preventing use-after-free.
- **Explicit `close().await`**: Dropping a `tokio_uring::fs::File` closes the descriptor
  asynchronously in the background; always call `file.close().await` when durability or
  immediate descriptor reclamation matters.
- **Thread-Per-Core Concurrency**: `tokio_uring::start` runs a `current-thread`
  runtime, and most `tokio-uring` handles are `!Sync`. Scale multi-core workloads by
  spawning dedicated OS threads, each owning its own `tokio-uring` runtime and sharded
  file handles.

## 4. Adoption Recommendations for ID (`D57`)

1. **Feature-Gate Behind Linux 5.10+ Detection**: Keep portable `tokio::fs` / `spawn_blocking`
   as the cross-platform default (macOS, Windows, older Linux kernels, restricted containers
   with `seccomp` blocking `io_uring_setup`), enabling `tokio-uring` as an opt-in Linux
   storage backend.
2. **Isolate Dedicated Storage Workers**: Run `tokio-uring` on dedicated storage I/O
   threads communicating with the main multi-threaded Tokio runtime over bounded channels
   so `!Sync` resource types never leak across work-stealing tasks.
3. **Probe Kernel Opcodes at Startup**: When using `io-uring` directly, inspect kernel
   support via `Probe` before enabling advanced opcodes and fall back cleanly if `ENOSYS`
   or `EPERM` is returned.
   | Crate | Abstraction Level | Key Primitives & Requirements | Ownership / Threading Model |
   | --- | --- | --- | --- |
   | **`tokio-uring`** | High-level async runtime wrapper over Tokio + `io_uring` | `tokio_uring::start`, `File::read_at` / `write_at`, `close().await`; requires **Linux kernel 5.10+** | Runs a `current-thread` runtime; most resource types are `!Sync`; scale via thread-per-core |
   | **`io-uring`** | Low-level safe/unsafe Linux ring bindings | `SubmissionQueue`, `CompletionQueue`, `Submitter`, `Probe`, `opcode`; prebuilt bindings for `x86_64`, `aarch64`, `riscv64`, `loongarch64`, `powerpc64` | Caller manages ring lifecycles, SQE submission, and buffer pinning invariants directly |
