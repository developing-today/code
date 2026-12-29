# Rust Reference: Character Type (`char`)

- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Batch / Cells**: `21513-b552` / Track D (`D733-D735`)
- **Primary Source**:
  - [Character type -- The Rust Reference](https://doc.rust-lang.org/reference/types/char.html)

## 1. Semantic Domain: Unicode Scalar Values

In Rust, the primitive `char` type represents a single **Unicode scalar value** -- any Unicode code point that is not a UTF-16 surrogate code point. This distinction separates `char` from:

- Raw bytes (`u8`), which carry no Unicode invariant.
- UTF-16 code units (`u16`), which can represent unpaired surrogates (`0xD800..=0xDFFF`).
- Extended grapheme clusters, which may consist of multiple scalar values (such as base characters plus combining marks or ZWJ sequences).

## 2. Memory Representation and Validity Invariant

Per the Rust Reference (`types/char.html`):

- A value of type `char` is represented as a **32-bit unsigned word** (`4` bytes).
- Valid bit patterns lie strictly in two disjoint ranges:
  - `0x0000` through `0xD7FF` (inclusive), or
  - `0xE000` through `0x10FFFF` (inclusive).
- **Immediate Undefined Behavior**: Constructing or transmuting a `char` with any bit pattern outside those two ranges -- including surrogate values (`0xD800..=0xDFFF`) or values above `0x10FFFF` -- is **immediate undefined behavior** (validity invariant violation), even if the value is never read or formatted.

## 3. Compiler & Systems Engineering Implications

- **Niche Optimization**: Because `char` excludes `0xD800..=0xDFFF` and `0x110000..=0xFFFFFFFF`, the compiler has a large pool of invalid bit patterns available for enum discriminant niches (for example, `Option<char>` has the same 4-byte size as `char`).
- **FFI and Deserialization Boundaries**: Foreign C `uint32_t` or `wchar_t` values MUST NOT be transmuted directly into `char`; callers must validate through checked constructors (`char::from_u32`) at the FFI boundary before entering safe Rust.
- **UTF-8 String Conversion**: Because every `char` is a guaranteed Unicode scalar value, encoding a `char` to UTF-8 is total and infallible (1 to 4 bytes), whereas decoding arbitrary byte slices requires UTF-8 validation.
