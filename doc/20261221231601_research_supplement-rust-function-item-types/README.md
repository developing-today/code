# Research Supplement: The Rust Reference -- Function Item Types

- **Primary source**: The Rust Reference, "Function item types" (`types/function-item.html`).
- **Canonical URL**: `https://doc.rust-lang.org/reference/types/function-item.html`
- **Track / Batch**: Track D (`D679-D681`) / `21513-b512`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Zero-Sized Unique Types

When referring to a declared function item by name (e.g., `foo` or `String::len`), the expression's type is **not** a function pointer (`fn(...) -> ...`), but a **unique, anonymous, zero-sized function item type** specific to that exact function (and its instantiated generic arguments).

- **`size_of_val(&foo) == 0`**: Because the target function address is statically encoded in the type itself, passing a function item to a generic callee `<F: Fn(...)>` incurs zero pointer storage and allows LLVM to emit direct calls and inline the callee aggressively.
- **Unnameable and distinct**: Two functions with identical signatures (`fn a(x: i32) -> i32` and `fn b(x: i32) -> i32`) have incompatible function item types. Attempting to return `a` in one branch of an `if` and `b` in the other fails type checking unless coerced to a common function pointer type `fn(i32) -> i32`.

## 2. Coercion to Function Pointers

A function item type implicitly coerces to a **function pointer type** (`fn(...) -> ...` with matching ABI, safety, and signature) at coercion sites (such as `let f: fn(i32) -> i32 = a;`, array literals, or `as` casts):

- Safe function items coerce to both `fn(...)` and `unsafe fn(...)`.
- `unsafe fn` items coerce only to `unsafe fn(...)`.
- Generic functions must have all type/const parameters resolved before coercing to a concrete function pointer, because a runtime function pointer references a single monomorphized symbol.

## 3. Built-In Trait Implementations

Every function item type automatically implements:

- `Fn`, `FnMut`, and `FnOnce` (for safe non-`extern` or Rust-ABI functions whose parameters/return match the call signature).
- `Copy`, `Clone`, `Sync`, `Send`, and `Unpin` (regardless of whether the function's parameter or return types are `Send`/`Sync`, because the zero-sized function item holds no data).
- `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Hash`, and `Debug` via coercion or standard compiler-generated impls (note: comparing two coerced function pointers for equality can be non-deterministic across codegen units / ICF unless guarded).

## 4. Practical Engineering Implications

- **Prefer `<F: Fn(...)>` over `fn(...)` in hot generic APIs**: Accepting generic `F` preserves zero-sized function item types for callers that pass named functions or non-capturing closures, avoiding indirect calls through a function pointer.
- **Use explicit `fn(...)` when erasing heterogeneity**: Collections of callbacks (e.g., dispatch tables `[fn(&mut State); 16]`) or `if/match` arms returning different functions require explicit coercion (`a as fn(_) -> _`) on at least one arm.
- **Avoid `size_of_val` surprises**: Taking `size_of_val(&my_fn)` returns `0`, whereas `size_of_val(&(my_fn as fn()))` returns `size_of::<usize>()`.
