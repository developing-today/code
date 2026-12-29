# Research Supplement: Rust 2024 Edition -- Newly `unsafe` `std::env::{set_var, remove_var}` & `CommandExt::before_exec`

- **Batch**: `21513-b129` (`code-producer-seat`)
- **Track / Cells**: Track D (`D169`-`D171`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Rust 2024 Edition soundness transition marking `std::env::set_var`, `std::env::remove_var`, and `std::os::unix::process::CommandExt::before_exec` as `unsafe`, along with migration constraints, from [The Rust Edition Guide: Newly `unsafe` Functions (Rust 2024)](https://doc.rust-lang.org/edition-guide/rust-2024/newly-unsafe-functions.html) and [Rust Release Notes](https://doc.rust-lang.org/releases.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `std::env::set_var` & `std::env::remove_var` Multithreaded Soundness

- **Why Process Environment Mutation Is `unsafe`**: On Unix/POSIX platforms, mutating the process environment (`setenv`/`unsetenv`) concurrently with any other thread reading the environment (`getenv`, including inside C libraries such as libc locale/DNS/time functions) is **Undefined Behavior** (data race on the global `environ` array). Rust originally exposed `set_var` and `remove_var` as safe functions; starting in the **2024 Edition**, both require an `unsafe` block so callers must uphold the single-threaded safety invariant.
- **Type-System Compatibility**: In addition to requiring `unsafe { ... }` at call sites, `std::env::set_var` and `std::env::remove_var` can no longer coerce to safe function pointers (`fn(...)`) and no longer implement the safe `Fn` family of traits.

### 2.2 `std::os::unix::process::CommandExt::before_exec`

- **Closure Safety Before `exec`**: `before_exec` runs an arbitrary closure in the forked child process between `fork()` and `exec()` -- an environment where only async-signal-safe operations are sound because locks held by other parent threads remain permanently locked in the child.
- **Edition Enforcement**: Deprecated since Rust 1.37 in favor of `unsafe fn pre_exec`, `before_exec` itself is now marked `unsafe` in the 2024 Edition so unmigrated legacy callers must explicitly audit and wrap the call in `unsafe`.

## 3. Architecture & Operational Guardrails

| Hazard                                                          | Root Cause                                                                                           | Guardrail                                                                                                                                              |
| --------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Silent UB in parallel `cargo test` runs mutating env vars       | Calling `unsafe { std::env::set_var(...) }` inside multi-threaded unit tests                         | Pass environment overrides to child processes via `Command::env()` / `Command::env_remove()` instead of mutating the test runner's process environment |
| Blindly wrapping `set_var` in `unsafe {}` during 2024 migration | Treating the Edition 2024 compiler error as mechanical boilerplate without auditing thread state     | Mutate process environment only at startup before spawning any threads (or thread pools/async runtimes), or eliminate global env mutation entirely     |
| Deadlock in forked child via `before_exec` / `pre_exec`         | Allocating memory or logging inside a post-fork closure while another thread held a heap/stdio mutex | Restrict `pre_exec` closures strictly to async-signal-safe syscalls (e.g., `dup2`, `setsid`, `setrlimit`)                                              |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Newly `unsafe` Functions -- The Rust 2024 Edition Guide](https://doc.rust-lang.org/edition-guide/rust-2024/newly-unsafe-functions.html)
- [Rust Release Notes -- Rust Documentation](https://doc.rust-lang.org/releases.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent UB in parallel `cargo test` runs mutating env vars | Calling `unsafe { std::env::set_var(...) }` inside multi-threaded unit tests | Pass environment overrides to child processes via `Command::env()` / `Command::env_remove()` instead of mutating the test runner's process environment |
  | Blindly wrapping `set_var` in `unsafe {}` during 2024 migration | Treating the Edition 2024 compiler error as mechanical boilerplate without auditing thread state | Mutate process environment only at startup before spawning any threads (or thread pools/async runtimes), or eliminate global env mutation entirely |
  | Deadlock in forked child via `before_exec` / `pre_exec` | Allocating memory or logging inside a post-fork closure while another thread held a heap/stdio mutex | Restrict `pre_exec` closures strictly to async-signal-safe syscalls (e.g., `dup2`, `setsid`, `setrlimit`) |
