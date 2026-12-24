# Rust Compiler Flag: `-Z small-data-threshold`

- **Batch / Cell**: `21513-b628` / Track I (`I829-I831`)
- **Primary Source**: [The Rust Unstable Book -- `-Z small-data-threshold`](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/small-data-threshold.html)
- **Design Origin**: [rust-lang/compiler-team MCP #689](https://github.com/rust-lang/compiler-team/issues/689)
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Purpose and Hardware Background

On several embedded and RISC architectures -- notably **RISC-V, MIPS, M68K, and Hexagon** -- the ABI dedicates a global pointer register (such as `gp` on RISC-V) to address frequently accessed small static variables via compact single-instruction register-relative offsets. To enable this code-size and latency optimization, LLVM places static objects whose size does not exceed a configured threshold into dedicated small-data ELF sections:

- `.sdata` (initialized small static data)
- `.sbss` (zero-initialized small static data)

The unstable `rustc` flag `-Z small-data-threshold=<bytes>` configures that maximum byte threshold for LLVM on targets that support small-data sections (matching the role of `-G` / `-msmall-data-limit` in GCC and Clang).

## 2. Operational Semantics and Use Cases

| Setting                         | Effect                                                                                                                                                                                                                                |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `-Z small-data-threshold=0`     | Disables small-data section placement, keeping all statics in standard `.data`/`.bss` sections (critical for kernels, bootloaders, or bare-metal code where the global pointer register is not initialized or cannot be relied upon). |
| `-Z small-data-threshold=<N>`   | Places static objects of size `<= N` bytes into `.sdata`/`.sbss` when supported by the target specification (`small-data-threshold-support`).                                                                                         |
| Target-Unsupported Architecture | Targets without small-data section support ignore or reject the option per `rustc_target` target spec configuration.                                                                                                                  |

## 3. Linker and Cross-Crate Consistency Caveats

1. **Global Pointer Initialization**: Bare-metal firmware enabling a non-zero threshold MUST initialize the target's global pointer register (e.g., `__global_pointer$` on RISC-V) in startup assembly before executing any Rust code that reads `.sdata`/`.sbss`.
2. **Linker Script Alignment**: Custom embedded linker scripts must place `.sdata` and `.sbss` contiguously within the addressable offset window of the global pointer symbol; overflowing that window causes link-time relocation truncation errors.
3. **Mixed-Language LTO and C FFI**: When linking Rust objects with C/C++ objects compiled by Clang/GCC on RISC-V or MIPS, align `-Z small-data-threshold` with the C compiler's `-msmall-data-limit` / `-G` setting (especially when disabling small data with `0` in kernel builds).

## 4. References

- [The Rust Unstable Book -- `small-data-threshold`](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/small-data-threshold.html)
- [rust-lang/compiler-team#689 -- Add `-Z small-data-threshold`](https://github.com/rust-lang/compiler-team/issues/689)
