# Research Supplement: `rustc` `-Z print-link-args` Linkage Debugging Flag

- **Batch**: `21513-b642` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I847-I849`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - Rust Release Notes (documenting `-Z print-link-args` for debugging linkage): https://doc.rust-lang.org/releases.html

## Overview

`rustc` introduced the unstable `-Z print-link-args` flag to print the exact command-line arguments passed by the compiler driver to the system linker during final artifact linkage. This visibility allows developers and build-system authors to diagnose missing native libraries, unexpected search paths (`-L`), symbol-export flags, and platform-specific CRT/runtime ordering issues.

## Diagnostic Role in Rust Build Pipelines

- **Full linker invocation inspection**: Prints the resolved linker executable and argument vector constructed from Cargo build scripts (`cargo:rustc-link-lib`, `cargo:rustc-link-search`, `cargo:rustc-link-arg`), target specification defaults, and `-C link-arg` / `-C link-args` flags.
- **Debugging linkage failures**: Particularly helpful when cross-compiling, integrating C/C++ static or dynamic libraries via FFI, or verifying that sanitizer, LTO, or relro linker flags are forwarded in the intended order.
- **Unstable flag lifecycle**: As an unstable `-Z` flag, `-Z print-link-args` was scoped to nightly/debugging workflows and is distinct from stable `-C` codegen flags; modern `rustc` toolchains also expose linker argument printing through `--print link-args` where stabilized/supported.

## Practical Considerations

1. **Noisy stdout / CI logs**: Printing full linker invocations can emit very long argument lists (especially on workspace binaries with many rlibs); enable only during targeted link-troubleshooting runs rather than default CI builds.
2. **Response files (`@file`)**: On platforms with command-line length limits (such as Windows), `rustc` may pass linker arguments through a temporary response file, so inspect both the printed command and any referenced response-file mechanism when reproducing a link failure manually.

## Applicability to `developing-today/code`

When troubleshooting native FFI linkage, Nix/hermetic toolchain sysroots, or cross-target linker flag ordering in `developing-today/code`, capture `rustc`'s emitted linker arguments to isolate compiler-generated flags from build-script or environment overrides.
