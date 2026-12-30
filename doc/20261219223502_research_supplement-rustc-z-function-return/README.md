# Research Supplement: `rustc -Z function-return` Compiler Flag (I547-I549)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track I (`I547-I549`)
- **Primary Source**: [function_return - The Rust Unstable Book](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/function-return.html)

## Overview

The nightly `rustc` compiler flag `-Z function-return` controls whether the compiler converts function return instructions (`ret`) into jumps (`jmp`) to an external return thunk symbol. This codegen control supports hardware speculative-execution mitigations (such as Retbleed) in kernels and hardened low-level binaries where direct `ret` instructions must be routed through a runtime-patched mitigation thunk.

## Flag Modes and Codegen Semantics

1. **`-Z function-return=keep`**:
   - Default non-converting behavior: emits standard function return instructions (`ret`) without rewriting them into external thunk jumps.
2. **`-Z function-return=thunk-extern`**:
   - Converts function returns (`ret`) into direct jumps (`jmp`) to an external thunk symbol provided by the linking environment (for example, `__x86_return_thunk` on x86 targets).
   - Because the thunk is external, the host runtime or kernel can select or binary-patch the exact mitigation sequence at boot time without recompiling Rust crates.

## Relevance to `developing-today/code`

- **Hardened Build Profiles**: Understanding `-Z function-return` alongside other security codegen flags (`-Z cf-protection`, `-Z branch-protection`) helps evaluate ABI and linking requirements when building Rust crates for hardened or kernel-adjacent environments.
- **Linker Contract Awareness**: Enabling `thunk-extern` requires the final link target to supply the external return thunk symbol; omitting it yields an unresolved-symbol link failure rather than a silent fallback.

## References

- The Rust Unstable Book, "function-return": https://doc.rust-lang.org/beta/unstable-book/compiler-flags/function-return.html
