# Research Supplement: Rust `#[unsafe(naked)]` Naked Functions and `naked_asm!` (RFC 2972 / Rust 1.88)

- **Track / Cells**: Track D (`D343`-`D345`)
- **Batch**: `21513-b260`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

Rust 1.88.0 (July 2025) stabilized **naked functions** via the `#[unsafe(naked)]` attribute and the dedicated `core::arch::naked_asm!` macro (originating in RFC 2972). A naked function emits zero compiler-generated prologue, epilogue, or ABI argument/return-value handling; its body must consist of a single `naked_asm!` invocation, giving OS kernels, embedded bootloaders, and `compiler-builtins` exact control over machine instructions while retaining Rust symbol mangling, generics, and object-format directives.

## 2. Design and Stabilization Mechanics

1. **Attribute and Body Contract**:
   - The `#[unsafe(naked)]` attribute is explicitly marked `unsafe` (following Edition 2024 unsafe-attribute rules) because the author must guarantee that the raw assembly body upholds the declared ABI (e.g., `extern "sysv64"` or `extern "C"`), function signature, and calling conventions.
   - The function body MUST contain a single `core::arch::naked_asm!` call. Unlike `asm!`, `naked_asm!` restricts operands to forms valid without compiler-managed register allocation (similar to `global_asm!`), eliminating ambiguous diagnostics and accidental compiler spills.
2. **Lowering Directly to Global Assembly**:
   - Earlier implementations lowered naked functions via LLVM's `naked` function attribute, which could still emit unexpected instructions and imposed unspecified LLVM semantics on non-LLVM backends (Cranelift, GCC).
   - The stabilized implementation lowers naked functions directly into global assembly (`global_asm!`-equivalent output), guaranteeing that the emitted machine code contains strictly the user-written instructions across all Rust codegen backends.
3. **Advantages Over Manual `global_asm!`**:
   - **Automatic Object-Format Directives**: Emits platform-appropriate `.section`, `.type`, and symbol directives automatically across ELF, Mach-O, and COFF.
   - **Rust Name Mangling and Generics**: Participates in Rust symbol mangling and supports generic parameters (including const generics), avoiding manual hardcoded symbol collisions.
   - **Co-Located Safety Documentation**: Keeps `/// SAFETY:` comments, attributes, and assembly in one function definition instead of splitting `unsafe extern` declarations from distant `global_asm!` blocks.

## 3. Ongoing Evolution and Usage Guardrails

- **`extern "custom"` Calling Conventions**: Many low-level naked routines (such as `__aeabi_idivmod` or interrupt trampolines) do not follow `extern "C"`. Ongoing compiler work adds `extern "custom"` so Rust callers cannot invoke such functions directly except via inline assembly.
- **Safety Review Checklist**: Always verify register preservation rules for the target ABI, stack alignment invariants on entry/exit, and explicit `ret` / jump termination so control never falls off the end of the symbol.

## 4. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216171200_research_supplement-rust-unsafe-naked-functions-naked-asm-rfc2972/README.md').read_text(); assert t.isascii()"`

## 5. Primary Sources

- Rust Blog (Folkert de Vries, July 3, 2025), "Stabilizing naked functions": `https://blog.rust-lang.org/2025/07/03/stabilizing-naked-functions/`
