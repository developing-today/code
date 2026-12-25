# Windows ARM64EC & ARM64X Hybrid DLL ABI in Rust (`#145154`): FLS Callbacks & LLVM 22.1.0 Floor (2026)

- **Slug**: `arm64ec-and-arm64x-rust-dll-abi-fls-and-llvm-221-2026`
- **Category**: DLL/Dynamic Linking, Windows-on-ARM Hybrid ABI & Rust/LLVM Codegen
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Windows ARM64EC/ARM64X DLL ABI & LLVM 22.1 Floor for `id` Starter](./arm64ec-arm64x-dll-abi-and-llvm-221-floor-for-id-starter.md)
  - [Windows PE/COFF Fast Linking (`lld-link` vs. `link.exe`), PDB GHASH & ARM64EC (2026)](./windows-pe-coff-fast-linking-lld-link-vs-msvc-link-and-arm64ec-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Shipping native Rust plugins, shell extensions, or COM/ODBC libraries on **Windows 11 ARM64** that must load seamlessly inside **both** native ARM64 and emulated x64 host processes requires **ARM64X** hybrid DLLs combining `aarch64-pc-windows-msvc` and `arm64ec-pc-windows-msvc` code (`/machine:arm64x`). Throughout 2025–2026, **`rust-lang/rust#145154`** exposed a severe failure mode: statically linking a Rust `arm64ec-pc-windows-msvc` library into an ARM64X DLL caused immediate **`0xc0000096` (privileged instruction)** crashes whenever loaded by an x64 process—even though standalone ARM64EC DLLs, pure C++ ARM64X DLLs, and ARM64 hosts loading the same Rust ARM64X DLL all worked ([rust-lang/rust#145154](https://github.com/rust-lang/rust/issues/145154)).

## 2. Two-Part Root Cause & 2026 Resolution

| Layer                                   | Defect                                                                                                                                                        | Confirmed Fix / Floor                                                                                                                                                                                          |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Rust `std` Thread-Local Destructors** | Rust's Windows `std` registered PE **TLS callbacks** that executed in x64 mode without transitioning cleanly into ARM64EC entry thunks inside ARM64X binaries | **`rust-lang/rust#148799`** switches Windows thread-local destructors from TLS callbacks to **FLS (Fiber Local Storage) callbacks** ([rust-lang/rust#145154](https://github.com/rust-lang/rust/issues/145154)) |
| **LLVM / `lld-link` Code Ranges**       | LLVM `< 22.1.0` (including `21.1.8`) emitted broken ARM64EC code-range metadata (`llvm/llvm-project#168119`)                                                  | **`LLVM 22.1.0` (`lld-link.exe`) or later** is confirmed required to link valid ARM64EC and ARM64X binaries                                                                                                    |

## 3. Workarounds & Failure Modes

- **Separate Architecture DLLs**: Where an older `rustc`/LLVM `< 22.1.0` toolchain is pinned, avoid `/machine:arm64x` static linking—either ship distinct ARM64 and ARM64EC DLLs or dynamically link Rust as a standalone ARM64EC DLL (which loads cleanly in x64 processes).
- **Silent Single-Host Testing Trap**: Because the defective ARM64X DLL loads cleanly in native ARM64 processes and only crashes (`0xc0000096`) when loaded by an **x64 process on Windows ARM64**, CI matrices that test only native ARM64 hosts miss the bug completely.

## 4. Concrete Relevance to `developing-today/code`

- **Windows Desktop & Plugin Packaging (`id`, `launchpad`)**: If `developing-today/code` ships Windows-on-ARM DLL plugins or system extensions, pin **LLVM 22.1.0+** and a Rust toolchain including `#148799` (FLS destructors), and test DLL loading from both ARM64 and x64 host processes.

## 5. Primary Citations

- [ARM64EC static libraries fail when linked into ARM64X DLLs — rust-lang/rust#145154 (Aug 2025–Apr 2026)](https://github.com/rust-lang/rust/issues/145154)
