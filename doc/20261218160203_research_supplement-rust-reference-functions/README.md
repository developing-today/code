# Research Supplement: The Rust Reference -- Functions

- **Batch**: `21513-b354` (`code-producer-seat`)
- **Track / Cells**: Track D (`D469`-`D471`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Functions_ -- https://doc.rust-lang.org/reference/items/functions.html

## 1. Function Qualifiers, Signature Grammar, and Zero-Sized Function Item Types (D469)

A Rust function item (`fn`) consists of optional qualifiers, an identifier, optional generic parameters, a parameter list of irrefutable patterns with explicit types, an optional return type (defaulting to unit `()`), an optional `where` clause, and a block body:

1. **Qualifiers Order**:
   - `const? async? unsafe? (extern Abi?)? fn`
   - `const fn`: Callable both at runtime and inside compile-time constant evaluation contexts (`const`, `static`, array lengths).
   - `async fn`: Desugars its return type `-> T` into `-> impl Future<Output = T>` capturing all input lifetimes; `const async fn` is not permitted on stable Rust.
   - `unsafe fn`: Marks a function with caller-upheld safety preconditions; calling it requires an `unsafe` block (and in Rust 2024, `unsafe` operations inside an `unsafe fn` body ALSO require an explicit inner `unsafe { ... }` block by default via `unsafe_op_in_unsafe_fn`).
   - `extern "ABI" fn`: Selects calling convention (`"Rust"` default, `"C"`, `"C-unwind"`, `"system"`, `"cdecl"`, `"stdcall"`, `"fastcall"`, `"aapcs"`, `"win64"`, `"sysv64"`, etc.).
2. **Unique Function Item Types vs. Function Pointers**:
   - Every `fn` item has its own unique, zero-sized, unnameable **function item type** (`fn() {foo}`) that coerces implicitly to a function pointer (`fn(...) -> ...`) when non-capturing, while allowing zero-cost monomorphization when passed to generic `F: Fn(...)` bounds.

## 2. Parameters, Destructuring Patterns, and Variadic Functions (D470)

- **Irrefutable Parameter Patterns**: Every parameter accepts any irrefutable pattern (e.g., `fn sum((a, b): (i32, i32)) -> i32`, `fn f(mut x: usize)`, `fn g(_: i32)`).
- **Drop Order of Parameters**: Function parameters are dropped in **reverse order of declaration** (right-to-left) after the function body finishes evaluating (and after local variables inside the body are dropped).
- **C-Variadic Parameters**: Only `unsafe extern "C" fn` (or `"C-unwind"`) declarations may use trailing `...` (defining a C-variadic function in Rust requires unstable `c_variadic`; calling foreign C-variadic functions via `extern "C"` blocks is stable).

## 3. Function Attributes and Spec-Gen Invariants (D471)

- **Key Built-In Function Attributes**:
  - `#[inline]`, `#[inline(always)]`, `#[inline(never)]`: Hints/directives to LLVM inlining across crate boundaries.
  - `#[cold]`: Hints the function is unlikely to be called, influencing branch layout and inlining.
  - `#[track_caller]`: Implicitly passes caller `core::panic::Location` through `Location::caller()`.
  - `#[must_use]`: Emits a warning if the returned value is discarded.
  - `#[no_mangle]` / `#[unsafe(no_mangle)]` (Rust 2024) and `#[export_name = "..."]`: Control exported linker symbol names.
- **Compiler & Spec-Gen Test Targets**:
  1. Verify two distinct functions with identical signatures have distinct zero-sized function item types (`size_of_val(&f1) == 0`) that both coerce to the same `fn(i32) -> i32` pointer type.
  2. Verify qualifier ordering (`async unsafe extern "C" fn` vs. invalid `unsafe async fn`) is enforced by the parser.
  3. Verify parameters drop in reverse declaration order after body locals drop.
  4. Verify refutable patterns in function parameters (e.g., `fn f(Some(x): Option<i32>)`) are rejected at compile time.
- **Primary Source**: The Rust Reference, *Functions* -- https://doc.rust-lang.org/reference/items/functions.html
