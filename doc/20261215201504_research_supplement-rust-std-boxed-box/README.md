# Research Supplement: Rust `std::boxed::Box<T>`

- **Batch**: `21513-b221` (`code-producer-seat`)
- **Track / Tasks**: Track D (`D292`, `D293`, `D294`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Rust Standard Library, `std::boxed`: https://doc.rust-lang.org/std/boxed/index.html
  - Rust Standard Library, `std::boxed::Box`: https://doc.rust-lang.org/std/boxed/struct.Box.html

## 1. Ownership Model, Memory Layout, and ZST Handling (D292)

`Box<T>` is Rust's simplest owned heap-allocation pointer (`Box<T, A = Global>`). It provides single ownership, automatic deallocation on `Drop`, recursive type indirection, and dynamically sized type (DST) ownership (`Box<str>`, `Box<[T]>`, `Box<dyn Trait>`):

- **Non-zero-sized values**: `Box<T, A>` allocates storage via allocator `A` (by default `Global`) with the layout of `T`, and has the same ABI/representation as a non-null pointer (`*mut T` for `T: Sized`, or a wide pointer for DSTs), enabling niche optimization in `Option<Box<T>>`.
- **Zero-sized types (ZSTs)**: `Box::new(())` or `Box<[T]>` of length 0 does **not** invoke the heap allocator; instead, it holds a well-aligned non-null dangling pointer. Custom raw-pointer code reconstructing boxes must account for ZSTs without passing dangling pointers to C `free()`.

## 2. Raw Pointer Interop: `Box::into_raw` and `Box::from_raw` (D293)

`Box` supports lossless two-way conversion with raw pointers for FFI and intrusive data structures:

```rust
let x = Box::new(42_i32);
let ptr: *mut i32 = Box::into_raw(x);
// ... pass `ptr` across FFI boundary ...
unsafe {
    drop(Box::from_raw(ptr));
}
```

### Mandatory Safety Invariants for `Box::from_raw`

1. **Matching allocator**: The pointer MUST have been allocated by Rust's `Global` allocator (for example, via `Box::into_raw`), never by C `malloc` or a different allocator.
2. **Matching layout and validity**: The pointee must be properly initialized and valid for type `T` with the exact same `Layout` (size and alignment) used during allocation.
3. **Unique ownership**: Reconstructing two `Box<T>` values from the same raw pointer causes a double-free (undefined behavior).

## 3. Owned DSTs and Deliberate Leaking (`Box::leak`) (D294)

- **Compact owned slices and strings**: Converting `String` -> `Box<str>` or `Vec<T>` -> `Box<[T]>` via `Box::from(...)` drops the spare capacity word (2 words instead of 3 words on 64-bit targets) when the collection is immutable after construction.
- **`Box::leak`**: Consumes a `Box<T>` and returns a `&'a mut T` (commonly `&'static mut T`), intentionally forfeiting automatic deallocation. Useful for one-time process-lifetime singletons or runtime-initialized static configuration tables; the leaked pointer can still be reclaimed later with `Box::from_raw` if no aliasing references remain.

## 4. Implementation Checklist for Spec-Gen Tooling

- Never free a `Box::into_raw` pointer with C `free()`, and never wrap a C `malloc` pointer in `Box::from_raw`.
- Prefer `Box<[T]>` / `Box<str>` over `Vec<T>` / `String` for long-lived, fixed-size metadata structures to save one pointer width per field.
- Reserve `Box::leak` for bounded startup/configuration allocations so long-running services never accumulate unbounded leaked memory.
