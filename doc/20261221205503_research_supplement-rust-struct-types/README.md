# Research Supplement: Rust Struct Types

- **Batch / Cell**: `21513-b507` / Track D (`D673-D675`)
- **Primary Reference**: The Rust Reference -- Struct types (`https://doc.rust-lang.org/reference/types/struct.html`) and Type Layout (`https://doc.rust-lang.org/reference/type-layout.html#representations`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Three Syntactic Forms

Rust supports three struct forms, all creating nominal product types with distinct type identities (even when field types are identical):

1. **Named-field struct**: `struct Point { x: f64, y: f64 }`
2. **Tuple struct**: `struct Meters(pub f64);` (fields accessed by numeric index `.0`, `.1`, and also defines a constructor function in the value namespace).
3. **Unit-like struct**: `struct Marker;` (zero fields; defines a constant value of the same name in the value namespace; always a zero-sized type with `size_of::<Marker>() == 0` and `align_of::<Marker>() == 1`).

## 2. Memory Layout and Representation Attributes

- **Default (`#[repr(Rust)]`)**: The compiler makes **no guarantee** about field ordering or padding placement, and may reorder fields to minimize padding and exploit niche values across nested fields.
- **`#[repr(C)]`**: Preserves declaration order and applies platform C struct alignment/padding rules, enabling safe FFI interoperability with C structs.
- **`#[repr(transparent)]`**: Valid on structs with at most one non-zero-sized field (with alignment > 1) and any number of 1-aligned ZST fields (`PhantomData<T>`); guarantees identical ABI and memory layout to that single field.
- **`#[repr(packed(N))]`**: Lowers struct alignment to at most `N` (removing inter-field padding); taking a direct reference `&s.field` to an unaligned field is a compile error / UB hazard (use `ptr::addr_of!` + `read_unaligned`).

## 3. Dynamically Sized Structs (`?Sized` Tail Field)

A struct may opt out of `Sized` on **at most its last field** (for example, `struct Packet<T: ?Sized> { header: u32, payload: T }`):

- The struct itself becomes a Dynamically Sized Type (DST) when instantiated with an unsized type such as `[u8]` or `dyn Trait`.
- Unsized coercions (`&Packet<[u8; 4]>` -> `&Packet<[u8]>`) work automatically, producing a wide pointer carrying the metadata (slice length or vtable pointer) of the tail field.

## 4. Zero-Sized Structs and Marker Patterns

- Any struct whose fields are all zero-sized (e.g., `PhantomData<T>`, `()`, or unit structs) has `size_of == 0`.
- Zero-sized structs incur zero runtime storage in arrays, `Vec`, and `HashMap<K, ()>` while enforcing compile-time type-state, variance, and drop-check invariants.
