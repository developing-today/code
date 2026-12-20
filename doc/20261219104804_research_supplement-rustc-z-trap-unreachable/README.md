# Research Supplement: rustc -Z trap-unreachable Codegen Flag

- **Batch**: `21513-b391` (Track I, cells `I517-I519`)
- **Primary Sources**:
  - Rust Issue #28728 (infinite-loop optimization motivating unreachable traps): <https://github.com/rust-lang/rust/issues/28728>
  - Rust Issue #142646 (nightly `-Zhelp` reference for `-Z trap-unreachable=val`): <https://github.com/rust-lang/rust/issues/142646>
  - LLVM Issue #174844 (`TrapUnreachable` / `-mllvm -trap-unreachable` behavior): <https://github.com/llvm/llvm-project/issues/174844>

## 1. Purpose and Default Behavior

`-Z trap-unreachable=val` controls whether `rustc` instructs LLVM (`TrapUnreachable`) to emit hardware trap instructions (such as `ud2` on x86 or `unreachable` on WebAssembly) when lowering `unreachable` IR terminators produced from MIR `TerminatorKind::Unreachable`.

`rustc` enables `TrapUnreachable` by default across targets as a defense-in-depth hardening measure. Rather than allowing execution that reaches an impossible control-flow point (for example, due to an optimizer bug or unsound `unsafe` code) to fall through silently into adjacent instructions, the CPU traps deterministically.

## 2. Historical Motivation and Trade-Offs

- **Issue #28728**: LLVM's forward-progress assumption elided a side-effect-free infinite loop, causing control flow to fall through into unreachable code after the loop. Enabling `TrapUnreachable` contained this class of failure to an immediate trap.
- **Code-Size Cost**: Measured overhead is negligible (roughly 0.0%-0.1%), which is why proposals to disable it by default were rejected in favor of retaining fail-fast hardening.
- **Cross-Toolchain / LTO Note**: When Clang performs final codegen on linked Rust bitcode (such as Linux kernel Rust inline helpers), `-mllvm -trap-unreachable` (often paired with `-mllvm -no-trap-after-noreturn`) must be passed explicitly so Clang preserves the same trap-on-unreachable semantics and prevents static analyzers like `objtool` from following impossible paths into adjacent functions.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Rust and LLVM issue URLs resolve.
