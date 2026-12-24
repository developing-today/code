# `rustc` Codegen Options: `-C force-frame-pointers`, `-C force-unwind-tables`, `-C debuginfo`, and `-C dwarf-version`

- **Track / Cells**: Track I (`I394`-`I396`)
- **Batch / Seat**: `21513-b299` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [The rustc book: Codegen Options](https://doc.rust-lang.org/rustc/codegen-options/index.html)

## 1. Stack-Walking and Unwinding Controls

Production profiling (eBPF `perf`, continuous flamegraphs) and crash/backtrace fidelity depend on how `rustc` emits frame pointers, unwind metadata, and DWARF sections.

| Codegen Option            | Accepted Values                                                                   | Operational Semantics                                                                                                                                                    |
| ------------------------- | --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `-C force-frame-pointers` | `y`/`yes`/`on`/`true` (or bare), `n`/`no`/`off`/`false`                           | Forces emitting frame pointers in function prologues (`yes`). Setting `no` merely stops _forcing_ them; target defaults still decide whether frame pointers are omitted. |
| `-C force-unwind-tables`  | `y`/`yes`/`on`/`true` (or bare), `n`/`no`/`off`/`false`                           | Forces emitting target unwind tables (`.eh_frame` / Windows `.pdata`). Passing `no` on a target that requires unwind tables produces a compiler error.                   |
| `-C debuginfo`            | `0`/`none`, `line-directives-only`, `line-tables-only`, `1`/`limited`, `2`/`full` | Controls DWARF/PDB richness from none (default) up to full type/variable debug info.                                                                                     |
| `-C dwarf-version`        | Integer DWARF version supported by target/LLVM                                    | Pins emitted DWARF format version on DWARF-based platforms for compatibility with older debuggers or symbolizers.                                                        |

## 2. Frame Pointers vs. Unwind Tables in Production

- **Low-Overhead Kernel Profilers (`perf`, eBPF)**: Frame-pointer stack walking (`-C force-frame-pointers=yes`) lets kernel samplers unwind stacks in O(depth) pointer chases without copying raw stack bytes into ring buffers or parsing `.eh_frame` DWARF CFI tables. The trade-off is dedicating one register (e.g., `rbp` on x86_64) and slight prologue/epilogue overhead.
- **Unwind Tables Under `panic=abort`**: Even when binaries are compiled with `-C panic=abort`, external crash reporters, `std::backtrace::Backtrace`, and DWARF-based profilers still rely on unwind tables unless `-C force-unwind-tables=no` is explicitly set (on targets where optional) to shrink binary size.

## 3. Selecting `-C debuginfo` Granularity

- **`line-tables-only`**: Ideal for production release builds where operators need symbolized file/line backtraces and profile attribution without shipping full variable, parameter, and type DWARF metadata.
- **`line-directives-only`**: Specialized minimal mode primarily intended for profiling on `nvptx*` targets; `line-tables-only` is preferred for general host targets.
- **`1` (`limited`) vs. `2` (`full`)**: `limited` omits full type/variable debug info while retaining function/line context; `full` emits complete debugger metadata for interactive GDB/LLDB sessions at higher link-time memory and artifact-size cost.
- **Toolchain Compatibility (`-C dwarf-version`)**: When deploying release binaries into environments with older `gdb`, `addr2line`, or crash-ingestion pipelines that lag LLVM's default DWARF version, pinning `-C dwarf-version=4` avoids unrecognized DWARF v5 section failures.
