# Research Supplement: `rustc` Unstable Flag -- `-Z sanitizer-cfi-generalize-pointers`

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track I (`I700-I702`)
- **Primary Standard**: The `rustc` Unstable Book -- `-Z sanitizer-cfi-generalize-pointers` (LLVM CFI / KCFI Type Metadata Encoding)
- **Related Flags**: `-Z sanitizer=cfi`, `-Z sanitizer=kcfi`, `-Z sanitizer-cfi-normalize-integers`, `-Z sanitizer-cfi-canonical-jump-tables`
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Motivation

Under LLVM forward-edge Control Flow Integrity (`-Z sanitizer=cfi` or `-Z sanitizer=kcfi`), `rustc` encodes each function's parameter and return types into an Itanium-style mangled type identifier (`!type` metadata). In C FFI callbacks, it is common for a C caller to invoke a Rust `extern "C"` function through a `void *` or `const void *` parameter slot while the Rust callback declares a typed pointer (`*mut MyCtx` or `&MyCtx`). Under strict CFI type checking, `*mut c_void` and `*mut MyCtx` produce different CFI type IDs and trigger an illegal-instruction trap at the indirect call site. `-Z sanitizer-cfi-generalize-pointers` relaxes pointer encoding so pointer types are generalized in CFI type metadata, enabling C/Rust FFI callback interoperability without disabling CFI globally.

## 2. Syntax and Behavior

```bash
rustc -Z sanitizer=cfi -C lto -C codegen-units=1 \
      -Z sanitizer-cfi-generalize-pointers src/lib.rs
```

- **Default**: Disabled (`false` / `no`). Every distinct pointee type (`*const T`, `*mut T`, `&T`, `&mut T`, `Box<T>`) hashes to a distinct CFI type identifier.
- **Enabled (`-Z sanitizer-cfi-generalize-pointers`)**: Pointer and reference types in CFI type-ID encoding are generalized into opaque pointer classes (e.g., `Pv` / `PKv` style generalizations matching Clang's `-fsanitize-cfi-icall-generalize-pointers`), collapsing distinct pointee types while still distinguishing pointer vs. non-pointer parameters and preserving arity.

## 3. Security vs. Compatibility Trade-Offs

| Dimension                   | Strict Pointer Encoding (Default)                             | `-Z sanitizer-cfi-generalize-pointers`                                                  |
| :-------------------------- | :------------------------------------------------------------ | :-------------------------------------------------------------------------------------- |
| C `void *` callback interop | Fails CFI check unless Rust signature also uses `*mut c_void` | Succeeds across `*mut T` / `*mut c_void` boundaries                                     |
| Equivalence class size      | Minimal (narrowest valid indirect call target set)            | Larger (functions differing only by pointee type share a jump table / hash)             |
| Cross-language Clang parity | Matches default Clang `-fsanitize=cfi-icall`                  | Matches Clang `-fsanitize-cfi-icall-generalize-pointers`                                |
| Arity & non-pointer checks  | Enforced                                                      | Still enforced (integers, floats, structs by value, and argument counts remain checked) |

## 4. Interaction with Other CFI Flags

1. **`-Z sanitizer-cfi-normalize-integers`**: Often combined with `-Z sanitizer-cfi-generalize-pointers` in Linux kernel Rust (`KCFI`) and mixed C/Rust projects so both integer width aliases (`c_long` vs `isize`) and opaque pointer callbacks interoperate cleanly.
2. **Whole-Build Consistency**: Every crate in the build graph (including `std` rebuilt via `-Z build-std`) and any C/C++ object files participating in CFI/KCFI indirect calls MUST agree on whether pointer generalization is enabled; mismatched type-ID encodings between caller and callee cause runtime CFI traps on valid calls.

## 5. Implementation & Audit Checklist for Spec-Gen

- Pair `-Z sanitizer-cfi-generalize-pointers` with `-Z sanitizer=cfi` (plus `-C lto`) or `-Z sanitizer=kcfi`; verify Clang C targets pass `-fsanitize-cfi-icall-generalize-pointers` in sync.
- Prefer explicit `#[cfi_encoding = "..."]` annotations on narrow FFI callback types when full-crate pointer generalization is wider than necessary.
- Verify `-Z build-std` is enabled when compiling with CFI flags so standard library indirect calls share identical generalized type IDs.
