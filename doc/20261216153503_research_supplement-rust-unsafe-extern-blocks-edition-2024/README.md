# Rust `unsafe extern` Blocks and `safe`/`unsafe` Foreign Items (RFC 3484 / Edition 2024)

- **Batch**: `21513-b257` (`Track D`, cells `D340`-`D342`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Why `unsafe extern` Exists

Declaring an `extern` block in Rust introduces a soundness obligation that the compiler cannot verify: the foreign symbol names, calling conventions, parameter/return types, and static layouts declared inside the `extern` block **must** match the linked C/foreign ABI implementation. An incorrect foreign signature can trigger immediate undefined behavior even before or during a call.

To make this proof obligation explicit (RFC 3484):

- **Rust 1.82.0 (October 2024)**: Stabilized `unsafe extern` blocks across all editions, together with per-item `safe` and `unsafe` qualifiers inside `unsafe extern` blocks.
- **Rust Edition 2024**: Plain `extern { ... }` blocks are no longer accepted; every `extern` block **must** be marked `unsafe extern`.

## 2. Syntax and Per-Item Safety Qualifiers

Inside an `unsafe extern` block, the block-level `unsafe` discharges the obligation that all declared signatures are accurate, while individual foreign functions and statics can declare whether _calling or reading_ them requires an `unsafe` block:

```rust
unsafe extern "C" {
    pub safe fn sqrt(x: f64) -> f64;
    pub safe static TAU: f64;
    pub unsafe fn free(ptr: *mut core::ffi::c_void);
    fn legacy_default_unsafe(); // omitted qualifier defaults to unsafe
}
```

| Item Form Inside `unsafe extern` | Call-Site Requirement                                     | Obligation Discharged at Declaration                                                                                |
| -------------------------------- | --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `safe fn` / `safe static`        | Callable / readable in safe Rust without `unsafe { ... }` | Author guarantees both signature accuracy **and** that every possible call/read is sound for all valid Rust inputs. |
| `unsafe fn` / `unsafe static`    | Requires `unsafe { ... }` at use site                     | Author guarantees signature accuracy; caller must uphold the foreign item's preconditions.                          |
| Unqualified `fn` / `static`      | Conservatively treated as `unsafe`                        | Same as explicit `unsafe fn` / `unsafe static`; explicit `unsafe` is preferred for clarity.                         |

## 3. Companion Change: Unsafe Attributes (`#[unsafe(attr)]`)

Alongside `unsafe extern`, Rust 1.82.0 introduced `#[unsafe(...)]` wrappers for attributes whose misuse can cause undefined behavior across linking/ABI boundaries -- becoming a hard error in Edition 2024 if written without `unsafe(...)`:

- `#[unsafe(no_mangle)]`
- `#[unsafe(link_section = "...")]`
- `#[unsafe(export_name = "...")]`

## 4. Migration and Audit Checklist

1. **Automated Edition Migration**: Run `cargo fix --edition` when upgrading crates to Edition 2024 to rewrite legacy `extern` blocks to `unsafe extern` and wrap `no_mangle`, `link_section`, and `export_name` in `#[unsafe(...)]`.
2. **Audit `safe` Foreign Items Strictly**: Mark a foreign `fn` or `static` as `safe` only when its ABI contract cannot cause UB for _any_ Rust-valid argument values (no raw-pointer dereferences, no null/lifetime preconditions, no unsynchronized mutation of statics).
3. **Document `// SAFETY:` on Every `unsafe extern` Block**: State the source header, linked library version, or bindgen provenance justifying why the declared FFI signatures match the linked binary.

## 5. Primary References

- The Rust Edition Guide -- _Unsafe extern blocks_ (Edition 2024): https://doc.rust-lang.org/edition-guide/rust-2024/unsafe-extern.html
- The Rust Reference -- _The `unsafe` keyword_ (`unsafe.extern`, `unsafe.attribute`): https://doc.rust-lang.org/reference/unsafe-keyword.html
- Rust Blog -- _Announcing Rust 1.82.0_ (October 17, 2024): https://blog.rust-lang.org/2024/10/17/Rust-1.82.0/
