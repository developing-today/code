# `rustc` Binary Hardening Codegen Options: `-C relro-level` (ELF) and `-C control-flow-guard` (Windows CFG)

- **Track / Cells**: Track I (`I397`-`I399`)
- **Batch / Seat**: `21513-b301` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [The rustc book: Codegen Options](https://doc.rust-lang.org/rustc/codegen-options/index.html)

## 1. Platform-Specific Linker & Codegen Hardening Controls

Memory-safe Rust crates frequently link against C/C++ dependencies or FFI runtimes where memory-corruption mitigations remain critical. `rustc` exposes two target-family hardening codegen flags:

| Flag                    | Accepted Values                                                                  | Target Scope & Mechanism                                                                                                                                                     |
| ----------------------- | -------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `-C relro-level`        | `off`, `partial`, `full`                                                         | **ELF targets** (Linux, BSDs; no effect on `*-windows-msvc`). Controls Relocation Read-Only (RELRO) protection of dynamic linker sections and the Global Offset Table (GOT). |
| `-C control-flow-guard` | `y`/`yes`/`on`/`true`/`checks` (or bare), `n`/`no`/`off`/`false` (default: `no`) | **Windows MSVC/CFG targets** (no effect on Linux ELF). Enables LLVM Windows Control Flow Guard (CFG) indirect-call target bitmap checks.                                     |

## 2. ELF RELRO Levels (`-C relro-level`)

- **`off`**: Disables RELRO; internal dynamic linker structures and the GOT remain writable at runtime.
- **`partial`**: Places `.init_array`, `.fini_array`, `.dynamic`, and non-PLT GOT entries in a read-only segment after dynamic relocation, while keeping `.got.plt` writable for lazy symbol binding.
- **`full`**: Combines RELRO with eager symbol binding (`-z now` / `BIND_NOW`), marking the entire GOT (including `.got.plt`) read-only before transferring control to the program -- preventing GOT-overwrite attacks at the cost of slightly slower startup relocation.

## 3. Windows Control Flow Guard (`-C control-flow-guard`)

- **`checks` / `yes` / `on`**: Directs LLVM to emit CFG indirect-call validation checks and valid-call-target metadata tables into PE/COFF objects, enabling the Windows loader and OS to terminate the process if an indirect call targets an invalid address.
- **Dependency Consistency**: Because CFG validates indirect call targets across linked objects, apply `-C control-flow-guard` via `RUSTFLAGS` (or `.cargo/config.toml` per-target `[target.<triple>]` blocks) so both the root binary and workspace/registry crates compile with matching CFG metadata.

## 4. Cross-Target CI Hygiene

Because `-C relro-level` is ignored on `*-windows-msvc` and `-C control-flow-guard` is Windows-only, scope these flags inside target-specific `.cargo/config.toml` sections (e.g., `[target.'cfg(target_os = "linux")']` and `[target.'cfg(target_env = "msvc")']`) rather than global `RUSTFLAGS` to keep cross-platform builds clean and avoid future unsupported-flag warnings.
