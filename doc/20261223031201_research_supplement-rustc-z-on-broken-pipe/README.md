# Rust Unstable Book: -Z on-broken-pipe (SIGPIPE Handling Modes)

- **Story**: developing-today/code #21513 (Refs #18437, Refs #20785)
- **Batch**: `21513-b565` (`code-producer-seat`)
- **Cells**: `I748`, `I749`, `I750`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`; awaiting integrator source verification and landing)

## Overview

The unstable `rustc` compiler flag **`-Z on-broken-pipe=<val>`** (tracking issue `rust-lang/rust#97889`) controls how the Rust standard library runtime configures Unix `SIGPIPE` signal disposition before entering `fn main()`, governing how programs respond to `std::io::ErrorKind::BrokenPipe` (`EPIPE`) when writing to closed pipes or sockets.

## Background: Default Rust Behavior vs. Unix CLI Conventions

- By default (when `-Z on-broken-pipe` is not passed), `libstd` sets `SIGPIPE` to `SIG_IGN` prior to `fn main()` so network servers and multi-threaded programs do not silently terminate when a remote peer closes a socket. Instead, writes return `EPIPE` (`std::io::ErrorKind::BrokenPipe`).
- Because `println!` and `print!` panic on write errors, Unix command-line tools written in Rust that are piped into utilities such as `head` or `grep -q` can print spurious `"failed printing to stdout: Broken pipe"` panic diagnostics (historically tracked in `rust-lang/rust#46016`).
- Meanwhile, when spawning child processes, `libstd` resets `SIGPIPE` so child processes do not unexpectedly inherit `SIG_IGN`.

## Flag Modes

The Rust Unstable Book documents three explicit values for `-Z on-broken-pipe`:

1. **`-Z on-broken-pipe=kill`**: Sets `SIGPIPE` to `SIG_DFL` before `fn main()`. Writing to a closed pipe terminates the process cleanly via `SIGPIPE` (typically exit status 141 in POSIX shells), matching conventional Unix CLI utilities without emitting a Rust panic message.
2. **`-Z on-broken-pipe=error`**: Explicitly sets `SIGPIPE` to `SIG_IGN` before `fn main()`, guaranteeing that broken-pipe writes surface as `EPIPE` (`std::io::ErrorKind::BrokenPipe`) for programmatic error handling (for example, using fallible `writeln!` calls instead of panicking `println!`).
3. **`-Z on-broken-pipe=inherit`**: Leaves the `SIGPIPE` signal disposition inherited from the parent process untouched. If invoked from a standard shell with `SIG_DFL`, broken pipes terminate the process; if invoked from a parent that ignored `SIGPIPE`, writes return `EPIPE`.

## Operational Guidance

- Because `-Z on-broken-pipe` is an unstable nightly compiler flag, stable-toolchain CLI crates that need quiet pipe termination should either check `io::ErrorKind::BrokenPipe` explicitly via `writeln!(io::stdout().lock(), ...)` or isolate platform-specific signal setup carefully.
- Network daemons and RPC servers should preserve `error` (`SIG_IGN`) semantics so disconnected clients produce recoverable I/O errors rather than process termination.

## Primary Sources

- [The Rust Unstable Book: -Z on-broken-pipe](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/on-broken-pipe.html)
- [GitHub rust-lang/rust#46016: Spurious broken pipe error messages in UNIX pipelines](https://github.com/rust-lang/rust/issues/46016)
