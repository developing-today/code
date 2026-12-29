# Research Supplement: rustc `-Z src-hash-algorithm` Unstable Compiler Flag

- **Batch**: `21513-b640` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I844-I846`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Rust Unstable Book -- `src_hash_algorithm`: https://doc.rust-lang.org/beta/unstable-book/compiler-flags/src-hash-algorithm.html
  - Rust compiler `-Z help` reference (tracking issue `#70401`, observed in `#142646`): https://github.com/rust-lang/rust/issues/142646

## Overview

The unstable `rustc` compiler flag `-Z src-hash-algorithm=val` selects the cryptographic hash algorithm that `rustc` uses when computing per-source-file checksums embedded in debug information. Debuggers and symbol servers consume these embedded file hashes to verify that local or retrieved source files match the exact source bytes compiled into a binary.

## Accepted Values and Semantics

- **Flag syntax**: `-Z src-hash-algorithm=<val>` (requires nightly `rustc` / unstable options).
- **Supported algorithms**:
  - `md5` -- 128-bit MD5 digest.
  - `sha1` -- 160-bit SHA-1 digest.
  - `sha256` -- 256-bit SHA-256 digest.
- **Debug info integration**: The chosen digest algorithm governs the source-file checksums written into debug metadata (such as DWARF line-number program MD5/checksums or PDB source file checksums where supported by the target debug format).
- **Tracking status**: Tracked upstream in `rust-lang/rust#70401`.

## Practical Considerations for Build Reproducibility & Tooling

1. **Debugger compatibility**: Certain debuggers and symbol-verification pipelines (for example, Windows PDB / SourceLink workflows or specific DWARF v5 consumers) expect a particular checksum algorithm (`sha256` or `md5`). Selecting an explicit algorithm ensures consistent verification across toolchains.
2. **Collision resistance vs. legacy tooling**: Prefer `sha256` when downstream debuggers support it, falling back to `md5` or `sha1` only when constrained by legacy debug-info consumers or format specifications.
3. **Cache and artifact determinism**: Changing `-Z src-hash-algorithm` alters emitted debug metadata bytes and therefore changes object-file and binary hashes even when source code is unchanged; keep the setting pinned per build profile.

## Applicability to `developing-today/code`

When auditing Rust build flags, reproducible-build pipelines, or debug-symbol verification specs in `developing-today/code`, treat `-Z src-hash-algorithm` as a nightly-only debuginfo checksum selector whose valid domain is `{md5, sha1, sha256}` rather than an arbitrary hash identifier.
