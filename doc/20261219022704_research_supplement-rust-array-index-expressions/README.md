# Research Supplement: Rust Reference Array and Index Expressions (D496-D498)

- **Batch**: `21513-b374` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Array and index expressions_, https://doc.rust-lang.org/reference/expressions/array-expr.html

## 1. Two Array Expression Forms

Rust array expressions (`[ ArrayElements? ]`) construct fixed-length `[T; N]` values via two distinct syntactic forms:

| Form                  | Syntax                                        | Semantics & Constraints                                                                                                                                                                                                                                                                                                    |
| --------------------- | --------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Element List**      | `[e1, e2, ..., eN]` (optional trailing comma) | Evaluates each expression of uniform type `T` in order to produce `[T; N]`.                                                                                                                                                                                                                                                |
| **Repeat Expression** | `[repeat_operand; length_operand]`            | `length_operand` MUST be a `usize` constant expression (literal or `const`). For `N > 1`, `repeat_operand` must either have a `Copy` type or be a `const` item / inline `const { ... }` block so each slot is initialized independently without requiring `Copy` (e.g., `const EMPTY: Vec<i32> = Vec::new(); [EMPTY; 2]`). |

## 2. Array and Slice Indexing (`IndexExpression`)

An index expression `container[index]` evaluates `index` (type `usize` for built-in arrays and slices, zero-based):

- **Place Context & Mutability**: Indexing a mutable array or slice yields an assignable mutable place (`arr[i] = val`).
- **Compile-Time vs. Runtime Bounds Checks**: Because array lengths are part of the type, indexing an array with a constant expression enables compile-time bounds checking (deny-by-default `unconditional_panic` lint). Dynamic indices undergo a runtime bounds check that panics the current thread on out-of-bounds access.
- **Trait Overloading (`Index` / `IndexMut`)**: Custom collections and maps overload `container[idx]` by implementing `core::ops::Index<Idx>` and `core::ops::IndexMut<Idx>` (which return `&Output` / `&mut Output` references, automatically dereferenced into a place expression).

## 3. Engineering Takeaways

1. **Use inline `const { ... }` or named `const` items in `[expr; N]`** to initialize arrays of non-`Copy` types (such as `Vec`, `Option<Mutex<T>>`, or `AtomicUsize`) cleanly without `MaybeUninit` or `core::array::from_fn` overhead when the initializer is const-evaluable.
2. **Prefer `.get(idx)` / `.get_mut(idx)` over `slice[idx]`** in library and parser code to eliminate panic paths on untrusted input indices.
3. **Keep `Index` implementations panic-free only where infallible or document panics explicitly**, since `Index::index` returns `&Self::Output` rather than `Option<&Self::Output>`.

- **Primary Source**: The Rust Reference, _Array and index expressions_, https://doc.rust-lang.org/reference/expressions/array-expr.html
  | Form | Syntax | Semantics & Constraints |
  | --- | --- | --- |
  | **Element List** | `[e1, e2, ..., eN]` (optional trailing comma) | Evaluates each expression of uniform type `T` in order to produce `[T; N]`. |
  | **Repeat Expression** | `[repeat_operand; length_operand]` | `length_operand` MUST be a `usize` constant expression (literal or `const`). For `N > 1`, `repeat_operand` must either have a `Copy` type or be a `const` item / inline `const { ... }` block so each slot is initialized independently without requiring `Copy` (e.g., `const EMPTY: Vec<i32> = Vec::new(); [EMPTY; 2]`). |
