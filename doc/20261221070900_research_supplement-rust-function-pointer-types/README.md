# Research Supplement: The Rust Reference -- Function Pointer Types

- **Track / Slice**: Track D (`D637-D639`)
- **Batch**: `21513-b480` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _Function pointer types -- The Rust Reference_, `https://doc.rust-lang.org/reference/types/function-pointer.html` (cross-referenced with _Function item types_ `https://doc.rust-lang.org/reference/types/function-item.html`, _External blocks_ `https://doc.rust-lang.org/reference/items/external-blocks.html`, and _Functions_ `https://doc.rust-lang.org/reference/items/functions.html`)

## 1. Function Pointer vs. Function Item Types

- **Function Pointer Type (`fn(...) -> R`)**: Refers to a function whose concrete identity is not necessarily known at compile time (an indirect call through a pointer-sized value).
- **Function Item Type**: Referencing a named `fn` item (or tuple-struct/enum-variant constructor) produces a unique, **zero-sized** function item type that calls the target directly; it coerces implicitly to the matching function pointer type at coercion sites (such as `let` annotations, function arguments, or match/if LUB branches).

## 2. Qualifiers, ABI Strings, and External-Block Coercion

- **`unsafe` Qualifier**: `unsafe fn(...) -> R` indicates that invoking the function pointer requires an `unsafe` context because the callee upholds invariants not checked by the compiler.
- **`extern "ABI"` Qualifier**: Specifies the calling convention (`extern "C" fn(...)`, `extern "sysv64" fn(...)`, `extern "stdcall" fn(...)`, etc.). Omitting the ABI string after `extern` defaults to `"C"`; omitting `extern` altogether defaults to `"Rust"` (whose ABI has no stability guarantees and always permits unwinding).
- **External Block Coercion**: When a function declared inside an `unsafe extern "abi" { ... }` block is coerced to a function pointer, its type is:
  - `for<'l1, ..., 'lm> unsafe extern "abi" fn(A1, ..., An) -> R` (or without `unsafe` when marked with the `safe` item qualifier inside an `unsafe extern` block in Edition 2024+).

## 3. Trait Implementations and Callability Rules

| Property                        | Function Item / Safe Rust `fn` Pointer                               | `unsafe` / Non-`"Rust"` ABI / `#[target_feature]`                                                                              |
| ------------------------------- | -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| `Copy`, `Clone`, `Send`, `Sync` | Implemented                                                          | Implemented                                                                                                                    |
| `Fn`, `FnMut`, `FnOnce`         | Implemented for safe `"Rust"` ABI functions without `target_feature` | **Not** implemented if the function has an `unsafe` qualifier, a `#[target_feature]` attribute, or an ABI other than `"Rust"`. |

## 4. Specification-Generation Relevance

1. **FFI Callback Signatures**: Explicitly emitting `extern "C"` (and `unsafe` where contracts are unchecked) on function pointer types guarantees calling-convention soundness across Rust/C boundaries.
2. **Indirect vs. Monomorphized Dispatch**: Distinguishing zero-sized function items (static dispatch) from `fn` pointers (dynamic indirect dispatch) clarifies whether generated generic APIs accept closures (`impl Fn`) or raw FFI callbacks (`extern "C" fn`).
