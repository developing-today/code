# Research Supplement: Rust `cfg(target_env = "...")` Predicate

- Batch: `21513-b645` (`code-producer-seat`)
- Track / Cells: Track D (`D853-D855`)
- References: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: https://doc.rust-lang.org/reference/conditional-compilation.html

## Overview

In the Rust Reference (`[cfg.target_env]`), `target_env` is a compiler-set
key-value conditional compilation predicate that provides further
disambiguating information about the target platform's ABI or standard C
library implementation.

## Core Specification Points

1. **Relationship to Target Triple**: Roughly corresponds to the fourth element
   of the Rust target triple, normalized to the core environment identifier
   (for example, embedded targets ending in `gnueabihf` define
   `target_env = "gnu"`).
2. **Historical Empty-String Behavior**: For historical reasons, `target_env`
   is only populated with a non-empty value when needed to disambiguate
   platforms that otherwise share `target_arch` and `target_os`. Many targets
   (such as standard macOS or bare-metal targets) therefore expose
   `target_env = ""`.
3. **Documented Example Values**: The Rust Reference lists example values
   including `""`, `"gnu"`, `"msvc"`, `"musl"`, `"sgx"`, `"sim"`, and
   `"macabi"`.
4. **Authoritative Inspection**: The exact `target_env` value emitted by
   `rustc` for any installed or built-in target can be queried directly via
   `rustc --print cfg --target <TARGET>`.

## Implementation Notes for Rust Specs

- Never assume `target_env` is non-empty on Unix targets; combine `target_os`
  and `target_env` predicates explicitly (for example,
  `all(target_os = "linux", target_env = "musl")`) when gating libc-specific
  FFI bindings or allocator behavior.
- Prefer `target_abi` when distinguishing ABI suffixes that do not alter the
  underlying C library environment.
