# Cargo Build Script Double-Colon Protocol: `cargo::error`, `cargo::warning`, and `cargo::metadata`

- **Track / Cells**: Track I (`I352`-`I354`)
- **Batch**: `21513-b268`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

Cargo build scripts (`build.rs`) communicate structured directives back to Cargo by printing specially prefixed lines to `stdout`. Historically, Cargo used a single-colon `cargo:<instruction>` prefix, which created an ambiguity between built-in Cargo instructions and arbitrary `KEY=VALUE` metadata forwarded to dependent crates via `links`.

Cargo extended the build directive syntax with the **`cargo::`** double-colon prefix (introduced in Cargo PR `#12201`, Rust 1.77+) to establish an unambiguous namespace for built-in directives, explicitly separate metadata via `cargo::metadata=KEY=VALUE` (clarified in `#13436`), and enable newer diagnostic directives such as `cargo::error=MESSAGE`.

## Why `cargo::` Replaced Ambiguous Single-Colon `cargo:`

Under the legacy `cargo:KEY=VALUE` syntax:

- Any unrecognized `cargo:foo=bar` line emitted by a crate with a `links` manifest key was silently interpreted as custom metadata (`DEP_<LINKS>_FOO=bar`) rather than flagged as a typo.
- Adding new built-in Cargo directives risked colliding with existing crate-defined metadata keys.

With the `cargo::` double-colon protocol:

- Built-in instructions use `cargo::<instruction>=<value>` (for example, `cargo::rerun-if-changed=PATH`, `cargo::rustc-cfg=KEY[="VALUE"]`, `cargo::rustc-env=VAR=VALUE`, `cargo::warning=MESSAGE`, `cargo::error=MESSAGE`).
- Dependent-crate metadata is explicitly namespaced as `cargo::metadata=KEY=VALUE`, allowing Cargo to diagnose misspelled built-in directives instead of silently treating them as metadata.

## Diagnostic Directives: `cargo::error` and `cargo::warning`

1. **`cargo::error=MESSAGE`**:
   - Displays a structured error diagnostic on the terminal and causes the build script step to fail cleanly without requiring `build.rs` to panic with a noisy Rust backtrace.
   - Multiple `cargo::error=...` lines can be emitted before exiting so users see all configuration or toolchain errors in a single build pass.
2. **`cargo::warning=MESSAGE`**:
   - Displays a build-script warning on the terminal for local/path packages (warnings from registry dependencies are normally suppressed by Cargo unless verbose output is requested).
   - Useful for flagging non-fatal fallback paths (such as missing optional native libraries or deprecated environment variables).

## MSRV and Workspace Adoption Guidelines

- **MSRV Gate**: Crates targeting an MSRV older than Rust 1.77 cannot emit `cargo::` double-colon directives (older Cargo versions ignore or misparse them), and crates using `cargo::error=MESSAGE` require a toolchain that supports that directive.
- **Consistency**: Within workspaces that meet the MSRV, migrating all `build.rs` scripts from `cargo:` to `cargo::` (and moving custom `links` exports to `cargo::metadata=KEY=VALUE`) prevents silent directive typos and aligns with current Cargo Book guidance.

## Primary Sources

- [The Cargo Book: Build Scripts Reference](https://doc.rust-lang.org/cargo/reference/build-scripts.html)
- [The Cargo Book: Changelog](https://doc.rust-lang.org/cargo/CHANGELOG.html)
