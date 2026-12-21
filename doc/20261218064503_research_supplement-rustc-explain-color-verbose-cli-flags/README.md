# `rustc` `--explain`, `--color`, and `--verbose` CLI Flags

- **Track / Cells**: Track I (`I442`, `I443`, `I444`)
- **Batch**: `21513-b335` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://doc.rust-lang.org/rustc/command-line-arguments.html

## 1. `--explain <OPT>` -- Built-In Error Code Documentation

Every indexed `rustc` compiler error carries a stable code such as `E0382` or `E0502`.

- Invoking `rustc --explain E0382` prints the embedded detailed explanation and minimal counterexample for that error code directly from the installed toolchain without requiring network access.
- Useful in offline build environments and CI triage scripts where the exact error semantics of the pinned compiler version matter.

## 2. `--color <auto|always|never>` -- Diagnostic Color Control

Controls ANSI color escape codes in compiler diagnostic output:

- `auto` (default): Emits color only when stderr is attached to a capable terminal.
- `always`: Forces ANSI color codes even when stderr is piped or redirected (useful for CI log viewers that render ANSI escapes).
- `never`: Strips ANSI escape sequences for plain-text log parsers, golden-file tests, and machine diffing.

## 3. `-v` / `--verbose` -- Extended Compiler Diagnostics

Enables verbose output when combined with other flags:

- Paired with `-V` / `--version` (`rustc -vV`), prints full toolchain metadata including release version, commit hash, commit date, host target triple, and LLVM version.
- Paired with compilation commands, exposes additional internal diagnostic context for debugging build-driver and linker invocations.
