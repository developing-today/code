# Rust 2024 environment-mutation and `pre_exec` audit

Audit record for developing-today/code#25268. Edition 2024 makes
`std::env::set_var` and `std::env::remove_var` `unsafe`: on Unix they
race with any other thread that reads the environment (including libc
calls such as `getaddrinfo` or `localtime` that read it internally), and
that race is undefined behaviour. The same audit covers
`CommandExt::pre_exec` hooks, which run in the child between `fork` and
`exec` and may only call async-signal-safe functions.

Refs #21513, #18437, #20785.

## 1. Request and plan

Find every `set_var` / `remove_var` call in the repo's Rust crates and
tests, move the ones that only configure a child process to
`Command::env()`, and check that every `pre_exec` hook calls only
async-signal-safe functions.

Plan: grep all Rust sources (vendored code excluded), classify each
site as production or test and say what serialises it, fix the sites
where a safe form exists, and record the rest with the reason they stay.

**Verified when:** no production site mutates the environment only to
pass a value to a child; every `pre_exec` hook is free of allocation and
other non-async-signal-safe calls; the changed code's tests pass
remotely (`cargo test -p fleet` for the PATH helper, and the id-worlds
build for the sandbox hook).

## 2. Method

```sh
git grep -nE "std::env::(set_var|remove_var)\(" -- '*.rs' ':!*/vendor/*'
git grep -n "pre_exec" -- '*.rs' ':!*/vendor/*'
```

Workspaces covered: `pkgs/fleet`, `pkgs/id`, `pkgs/atlas-search` and
`pkgs/dht`. atlas-search and dht have no sites.

## 3. Environment mutation

### Production code

| Site                                          | What it does                                                                  | Verdict                                                                                                                                                                                                                                                                                                                                                                                                               |
| --------------------------------------------- | ----------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `fleet/src/actions.rs` (`install_put_helper`) | Prepended the session bin dir to this process's `PATH` for the agent's shells | **Fixed.** The helper now returns the new `PATH`, stored on the agent context and set on each spawned shell with `Command::env("PATH", …)`. The process environment is no longer touched. An empty inherited `PATH` no longer leaves a trailing `:`, which would have put the current directory on the search path.                                                                                                   |
| `fleet/src/session_state.rs` (`initialize`)   | Exports the resolved session id as `FLEET_SESSION_ID` for this process        | **Narrowed.** The write now happens only when the id differs from the environment. The usual case (the id came from `FLEET_SESSION_ID`) no longer writes. The remaining write is needed because later code and children in the same process read the variable. `main` reaches it from command dispatch; `gh.rs` and `gh_metadata.rs` also call `initialize`, and that no thread is live on those paths is not proven. |

Follow-up for `session_state`: carry the session id in an explicit
context (a `OnceLock<String>` read by the in-process callers, and
`Command::env` for children) so the environment write can go entirely.
That touches every reader of `FLEET_SESSION_ID` in the fleet crate, so
it is left as its own change.

### Test code

Every other site is inside a `#[cfg(test)]` module or an integration
test. These tests change a variable that the code under test reads
in-process, so `Command::env` does not apply. What matters is that no
other test in the same binary reads the variable at the same time.

| Site                                                            | Serialised by                                                            |
| --------------------------------------------------------------- | ------------------------------------------------------------------------ |
| `fleet-queue/src/placement.rs` (3 tests)                        | `STORE_ENV_LOCK`                                                         |
| `fleet-queue/src/client/placement_emit.rs`                      | `ENV_LOCK`                                                               |
| `fleet-queue/src/turso_queue/closed_bound.rs`                   | `ENV_LOCK`, with a guard that restores the previous value on drop        |
| `fleet-queue/src/secrets_broker.rs`                             | Variable read only by this module's watermark test                       |
| `fleet-queue/src/turso_queue/actions_exec.rs`                   | Variable read only by this module's OIDC path                            |
| `fleet-search/src/serve.rs`                                     | Removes and restores `ATLAS_SEARCH_SERVICE_CONFIG`; no lock              |
| `fleet-secrets/src/lib.rs`                                      | Saves, changes and restores `FLEET_OP_VAULT` / `FLEET_OP_FIELD`; no lock |
| `fleet/src/gh.rs` (`FLEET_GH_ORDER`, backup owners, shim guard) | Variables read only by the tests that set them                           |
| `id/src/foreign_libsql.rs`                                      | `TEST_LIBSQL_TOKEN`, written once and read only by this test             |
| `id-web/tests/default_home_routes.rs`                           | `ID_APPS_DIR`, set and removed inside one test                           |

These are sound as long as no concurrently running test reads the same
variable, and today none does. They still share the process with every
other test thread, and libc functions read the environment too, so the
strict reading of the Edition 2024 safety contract is not met. The
lasting fix is to inject the value (a config struct or a function
argument) rather than read it from the environment in the code under
test. Two sites are the best first candidates, because they change
real configuration names without a lock:

- `fleet-secrets/src/lib.rs`: `FLEET_OP_VAULT` / `FLEET_OP_FIELD`.
- `fleet-search/src/serve.rs`: `ATLAS_SEARCH_SERVICE_CONFIG`.

## 4. `pre_exec` hooks

| Site                                                     | Calls in the hook                                                                                                              | Verdict                                                                                                                                                                                                                                                                                                                                                                                                  |
| -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `fleet-orgs/src/jwt.rs`                                  | `fcntl(F_GETFD)`, `fcntl(F_SETFD)`, `io::Error::last_os_error`                                                                 | Safe. `last_os_error` reads `errno` and builds an OS-code error without allocating.                                                                                                                                                                                                                                                                                                                      |
| `fleet-proxy/src/client.rs` (two sites)                  | `setsid`, `last_os_error`                                                                                                      | Safe.                                                                                                                                                                                                                                                                                                                                                                                                    |
| `id-worlds/src/world_compile.rs` (`apply_rlimits`)       | `setrlimit` three times, `last_os_error`                                                                                       | Safe.                                                                                                                                                                                                                                                                                                                                                                                                    |
| `id-worlds/src/world_native.rs` (`apply_native_sandbox`) | `prctl` (no-new-privs, dumpable), Landlock syscalls, `setrlimit`, seccomp `prctl`; the BPF program is a fixed-size stack array | **Fixed.** One error path built `io::Error::new(InvalidInput, "filter too long")`, which allocates a boxed error in the child. It now returns `io::Error::from_raw_os_error(2006)`, next to the hook's existing 2001 to 2005 codes. The path is unreachable today (the filter length is a compile-time bound), but allocation after `fork` in a multithreaded parent can deadlock on the allocator lock. |
| `id/tests/cli_integration.rs`                            | `getrlimit`, `setrlimit`, `mem::zeroed` on the stack                                                                           | Safe.                                                                                                                                                                                                                                                                                                                                                                                                    |

Rule for new hooks: call only raw syscalls or libc functions listed as
async-signal-safe in POSIX, build every value the hook needs before
`spawn`, and report failure with `io::Error::last_os_error()` or
`io::Error::from_raw_os_error(code)`. Never format, allocate, lock or log
inside the hook.
