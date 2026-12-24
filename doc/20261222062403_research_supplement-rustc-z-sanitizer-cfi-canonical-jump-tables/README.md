# Research Supplement: `rustc` Unstable Flag -- `-Z sanitizer-cfi-canonical-jump-tables`

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track I (`I697-I699`)
- **Primary Standard**: The `rustc` Unstable Book -- `-Z sanitizer-cfi-canonical-jump-tables` (LLVM Control Flow Integrity)
- **Related Flags**: `-Z sanitizer=cfi`, `-Z sanitizer-cfi-generalize-pointers`, `-Z sanitizer-cfi-normalize-integers`, `-C lto`
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Motivation

LLVM's forward-edge Control Flow Integrity (`-Z sanitizer=cfi`) validates indirect function calls by rewriting address-taken functions into **CFI jump tables** grouped by encoded type metadata (`!type`). By default (`-Z sanitizer-cfi-canonical-jump-tables=yes`), LLVM makes the jump table entry the **canonical address** of each address-taken function across the LTO unit so that function pointer equality (`fn_a as usize == fn_b as usize`) behaves consistently. `-Z sanitizer-cfi-canonical-jump-tables=no` disables canonical jump tables, keeping the real function body address as the canonical symbol while emitting local jump table entries only for CFI-checked call sites.

## 2. Syntax and Default Behavior

```bash
rustc -Z sanitizer=cfi -C lto -C codegen-units=1 \
      -Z sanitizer-cfi-canonical-jump-tables=no src/lib.rs
```

| Value                           | LLVM Module Flag (`CFI Canonical Jump Tables`) | Behavior                                                                                                                                                                                                                                                     |
| :------------------------------ | :--------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `yes` / `on` / `true` (default) | `1`                                            | Jump table entry is the canonical address of address-taken functions. Preserves C/Rust function pointer identity across modules in the same LTO unit.                                                                                                        |
| `no` / `off` / `false`          | `0`                                            | Real function body remains the canonical symbol address. Avoids symbol interposition / PLT / export issues when linking against non-CFI code or dynamic libraries, at the cost of breaking cross-module pointer equality between CFI and non-CFI references. |

## 3. Technical Mechanics and Trade-Offs

1. **Prerequisite Flags**: Requires `-Z sanitizer=cfi` and whole-program LTO (`-C lto` or `-C lto=thin` with `-C codegen-units=1` depending on target); has no effect when CFI is disabled.
2. **LLVM IR Emission**: Sets the module metadata flag `!"CFI Canonical Jump Tables", i32 0` (when `no`) or `i32 1` (when `yes`), matching Clang's `-fno-sanitize-cfi-canonical-jump-tables` / `-fsanitize-cfi-canonical-jump-tables`.
3. **Why Disable Canonical Jump Tables (`=no`)**:
   - **Mixed CFI / Non-CFI Binaries & DSOs**: When a Rust staticlib/cdylib compiled with CFI exports symbols consumed by non-CFI C/C++ code or dynamic loaders, canonical jump tables can interfere with symbol resolution, `dlsym`, or function-address inspection tools.
   - **Cross-Language FFI**: Matches Clang builds that pass `-fno-sanitize-cfi-canonical-jump-tables` (required for consistent LTO module flag merging; conflicting module flags between Rust and Clang bitcode cause an LLVM LTO link error).
4. **Risks of `=no`**:
   - Indirect calls through function pointers obtained from external non-CFI modules may point directly to the function body rather than the jump table entry, causing CFI check failures unless `-Z sanitizer=cfi` cross-DSO mode or appropriate allowlists are configured.
   - Pointer equality comparisons (`f1 == f2`) between a jump-table reference and a direct symbol reference can evaluate to `false` for the same underlying function.

## 4. Implementation & Audit Checklist for Spec-Gen

- Verify `-Z sanitizer-cfi-canonical-jump-tables` is paired with `-Z sanitizer=cfi` and LTO (`-C lto`); reject or warn on mismatched LTO module flags in mixed Rust/Clang builds.
- Ensure Clang/C++ FFI targets participating in cross-language LTO pass matching `-fsanitize-cfi-canonical-jump-tables` / `-fno-sanitize-cfi-canonical-jump-tables` flags.
- Audit code relying on `fn` pointer identity (`std::ptr::fn_addr_eq`) before enabling `=no`.
- Keep `-Z` flags gated to nightly toolchains and document exact `RUSTFLAGS` for integrator verification.
