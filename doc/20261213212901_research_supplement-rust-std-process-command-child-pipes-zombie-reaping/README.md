# Research Supplement: Rust `std::process::Command` & `Child` -- Pipe Deadlocks, Zombie Reaping & Windows `.bat` Risks

- **Batch**: `21513-b127` (`code-producer-seat`)
- **Track / Cells**: Track D (`D166`-`D168`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes subprocess lifecycle, zombie-reaping obligations, pipe-buffer deadlock mechanics, and platform argument-splitting caveats from [Rust Standard Library: `std::process`](https://doc.rust-lang.org/std/process/index.html), [`std::process::Command`](https://doc.rust-lang.org/std/process/struct.Command.html), [`std::process::Child`](https://doc.rust-lang.org/std/process/struct.Child.html), and [`src/std/process.rs`](https://doc.rust-lang.org/src/std/process.rs.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 No `Drop` Reaping & Zombie Process Exhaustion

- **Explicit `wait()` Requirement**: `std::process::Child` deliberately has **no `Drop` implementation** that kills or waits on the child process. If a `Child` handle goes out of scope without calling `wait()` (or `wait_with_output()` / `try_wait()` until exit), the child keeps running and -- once terminated -- remains in the OS process table as a **zombie** until reaped.
- **Long-Running Service Impact**: Dropping `Child` handles without waiting in long-lived daemons leaks OS process table entries and can eventually exhaust system PIDs.

### 2.2 Bidirectional Pipe Deadlocks & Windows Argument Escaping

- **OS Pipe Buffer Deadlock**: When both `stdin` and `stdout` (or `stderr`) are configured with `Stdio::piped()`, writing large input to `ChildStdin` synchronously on the same thread before draining `ChildStdout` can deadlock: if the child fills its OS stdout pipe buffer, the child blocks waiting for the parent to read stdout and stops reading stdin, while the parent blocks writing stdin. Rust's official docs show taking `child.stdin.take()` and writing from a separate thread so stdout is drained concurrently (e.g., via `wait_with_output()`).
- **Windows `CreateProcessW` & `.bat` Special Handling**: `Command::arg()` avoids Unix shell injection by passing `argv` directly, but on Windows `CreateProcessW` concatenates a single command-line string and automatically invokes `cmd.exe /c` when the target is a `.bat` file -- introducing batch-parser metacharacter risks unless untrusted input is strictly validated.

## 3. Architecture & Operational Guardrails

| Hazard                                                     | Root Cause                                                                                                | Guardrail                                                                                                                     |
| ---------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| Zombie (`<defunct>`) process accumulation & PID exhaustion | Spawning with `Command::spawn()` and dropping `Child` on early return or timeout without calling `wait()` | Always pair `kill()` with `wait()` (or use `Command::output()` / `status()` / RAII wrapper that reaps on drop)                |
| Parent/child hang on large piped I/O                       | Writing to `ChildStdin` and reading `ChildStdout`/`ChildStderr` sequentially on one thread                | Take `child.stdin.take()` into a background writer thread (and drop it to send EOF) while draining stdout/stderr concurrently |
| Command injection on Windows `.bat` invocations            | Passing unvalidated user arguments to batch files via `Command::new("tool.bat")`                          | Invoke native executables directly, validate untrusted arguments against an allowlist, and avoid `.bat` wrappers              |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`std::process` Module -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/process/index.html)
- [`std::process::Command` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/process/struct.Command.html)
- [`std::process::Child` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/process/struct.Child.html)
- [`std/process.rs` Source -- Rust Standard Library](https://doc.rust-lang.org/src/std/process.rs.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Zombie (`<defunct>`) process accumulation & PID exhaustion | Spawning with `Command::spawn()` and dropping `Child` on early return or timeout without calling `wait()` | Always pair `kill()` with `wait()` (or use `Command::output()` / `status()` / RAII wrapper that reaps on drop) |
  | Parent/child hang on large piped I/O | Writing to `ChildStdin` and reading `ChildStdout`/`ChildStderr` sequentially on one thread | Take `child.stdin.take()` into a background writer thread (and drop it to send EOF) while draining stdout/stderr concurrently |
  | Command injection on Windows `.bat` invocations | Passing unvalidated user arguments to batch files via `Command::new("tool.bat")` | Invoke native executables directly, validate untrusted arguments against an allowlist, and avoid `.bat` wrappers |
