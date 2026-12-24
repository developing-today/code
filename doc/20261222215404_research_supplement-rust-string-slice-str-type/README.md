# Rust Reference: String Slice Type (`str`)

- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Batch / Cells**: `21513-b554` / Track D (`D736-D738`)
- **Primary Sources**:
  - [String slice type -- The Rust Reference](https://doc.rust-lang.org/reference/types/str.html)
  - [Glossary -- The Rust Reference](https://doc.rust-lang.org/reference/glossary.html?highlight=crate)

## 1. Dynamically Sized Type (DST) and Pointer Layout

Per the Rust Reference (`types/str.html`):

- `str` is a **dynamically sized type (DST)** (`!Sized`), so it cannot be stored directly on the stack by value and can only be instantiated behind a pointer type -- most commonly a shared reference (`&str`), mutable reference (`&mut str`), or smart pointer (`Box<str>`, `Rc<str>`, `Arc<str>`).
- **Layout Equivalence**: The memory layout of `&str` is identical to the layout of `&[u8]` (a wide/fat pointer consisting of a data pointer and a byte length).

## 2. UTF-8 Safety Invariant

- **Library-Level UTF-8 Contract**: The Rust standard library enforces an extra safety invariant on `str`: all standard-library methods operating on `str` assume and preserve that the underlying byte sequence is **valid UTF-8**.
- **Safe vs. Unsafe Construction**: Converting arbitrary `&[u8]` buffers into `&str` must pass through UTF-8 validation (`std::str::from_utf8`). Bypassing validation with `std::str::from_utf8_unchecked` on non-UTF-8 bytes violates the library safety invariant and can trigger undefined behavior in downstream string operations (such as char iteration or indexing checks).

## 3. Systems & Parser Engineering Implications

- **Zero-Copy Views**: Because `&str` shares the exact pointer+length layout of `&[u8]`, validated network frames, memory-mapped files, and arena-allocated buffers can be sliced into `&str` with zero allocation once UTF-8 validity is verified at the ingress boundary.
- **Byte-Indexed Slicing**: Because UTF-8 is a variable-width encoding (1 to 4 bytes per Unicode scalar value), indexing a `str` uses byte offsets and panics at runtime if a slice boundary falls inside a multi-byte UTF-8 code point rather than on a valid character boundary.
