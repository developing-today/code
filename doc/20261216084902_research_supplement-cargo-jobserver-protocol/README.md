# Cargo Jobserver Protocol (`CARGO_MAKEFLAGS` and Token-Based Build Concurrency)

- **Batch**: `21513-b243` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I319`-`I321`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Problem Addressed

A single `cargo build` invocation spawns a tree of concurrent processes: multiple `rustc` invocations (each potentially running parallel LLVM codegen units), `build.rs` build scripts, C/C++ compilers via the `cc` crate, and external build systems such as `make` or `cmake`. Without cross-process coordination, each child would size its own thread pool to the host CPU count, causing severe CPU oversubscription and memory thrashing.

Cargo implements the GNU Make jobserver protocol (via the Rust `jobserver` crate) to enforce a global concurrency budget across the entire build process tree.

## 2. Wire Interface and OS Transports

Cargo propagates jobserver handles to child processes through the `CARGO_MAKEFLAGS` environment variable (and accepts an inherited jobserver from a parent `make`, `ninja >= 1.13`, or runner via `MAKEFLAGS` / `CARGO_MAKEFLAGS`):

- **Flag format**: `--jobserver-auth=<spec>` (legacy `--jobserver-fds=R,W` on older POSIX Make).
- **Unix / POSIX transport**: Either an anonymous pipe (inherited read/write file descriptors `R,W`) or a named FIFO (`fifo:<path>` in GNU Make 4.4+ and modern `jobserver` crate releases). Each single byte present in the pipe/FIFO represents one available job token.
- **Windows transport**: A named Windows semaphore (`--jobserver-auth=<semaphore_name>`), where acquiring/releasing a token maps to waiting on and releasing semaphore counts.

## 3. Token Accounting and Implicit Token Rule

1. **Implicit token**: Every running process is granted **one implicit token** by its parent before spawning; it does not read from the jobserver to execute its first unit of work.
2. **Additional parallelism**: Before launching a second concurrent task (for example, an extra `rustc` codegen thread or a parallel C compilation in `build.rs`), the process must acquire a token by reading one byte from the pipe/FIFO (or decrementing the Windows semaphore).
3. **Mandatory release**: When a secondary task finishes, the process MUST write the byte back to the pipe/FIFO (or release the semaphore) so sibling processes can reuse the slot. Losing tokens permanently reduces effective parallelism for the rest of the build.
4. **Scope boundary**: The jobserver governs build-time compilation (`rustc`, `build.rs`, native toolchains); the default Rust test harness (`libtest`) manages test thread concurrency independently unless a runner explicitly coordinates it.

## 4. Practical Integration Patterns

- **Outer orchestration**: Invoking `cargo` from GNU Make (`+cargo build`) or a jobserver-aware runner lets Cargo inherit the parent's token pool instead of creating an independent `-j` pool.
- **Build scripts (`build.rs`)**: Crates such as `cc` and `cmake` automatically read `CARGO_MAKEFLAGS` and forward `--jobserver-auth` so native C/C++ builds share Cargo's `-j` budget without oversubscribing CI runners.

## 5. Sources

- The Cargo Book -- Environment Variables (`CARGO_MAKEFLAGS`): https://doc.rust-lang.org/cargo/reference/environment-variables.html
- `cargo-mutants` Jobserver Reference: https://mutants.rs/jobserver.html
