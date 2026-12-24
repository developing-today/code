# Research Supplement: Rust Textual Types (`char` and `str`)

- **Batch / Cell**: `21513-b503` / Track D (`D667-D669`)
- **Primary Reference**: The Rust Reference -- Textual types (`https://doc.rust-lang.org/reference/types/textual.html`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Type Definitions

Rust defines two primitive textual types:

1. **`char`**: Represents a single **Unicode Scalar Value (USV)**, defined as any Unicode code point in the ranges `0x0000..=0xD7FF` or `0xE000..=0x10FFFF`. UTF-16 surrogate code points (`0xD800..=0xDFFF`) and values above `0x10FFFF` are invalid `char` values.
2. **`str`**: A dynamically sized type (DST) representing a sequence of UTF-8 encoded bytes. Because `str` does not implement `Sized`, it is almost always used behind a pointer indirection such as `&str`, `Box<str>`, `Rc<str>`, or `Arc<str>`.

## 2. Memory Layout and Niche Optimization

- **`char` layout**: Always 4 bytes (32 bits) with alignment equal to `align_of::<u32>()` (4 bytes on standard targets). Its value space excludes `[0xD800, 0xDFFF]` and `[0x110000, 0xFFFFFFFF]`, providing abundant invalid bit patterns (niches).
- **Niche optimization**: Because `char` has invalid bit patterns, `Option<char>` is guaranteed by rustc's niche optimization to occupy 4 bytes (`size_of::<Option<char>>() == 4`) rather than 8 bytes.
- **`&str` wide pointer layout**: Represented identically to `&[u8]` as a fat (wide) pointer containing a non-null data pointer (`*const u8`) and a `usize` byte length (not code point count or grapheme cluster count). Note that the Rust Reference does not guarantee field ordering inside wide pointers across compiler versions.

## 3. Validity Invariants and Undefined Behavior

- Constructing a `char` with a bit pattern outside `0x0000..=0xD7FF` or `0xE000..=0x10FFFF` (for example via `transmute` or `char::from_u32_unchecked`) is immediate **Undefined Behavior (UB)**.
- Constructing a `&str` whose backing byte slice is not valid UTF-8 (via `std::str::from_utf8_unchecked`) violates the library safety invariant of `str`. While `str` is currently a library-level UTF-8 invariant rather than a language-level validity invariant in all unsafe contexts, standard library methods rely on valid UTF-8 for memory safety, so invalid UTF-8 in `&str` leads to UB.

## 4. Indexing, Slicing, and Iteration Semantics

- Direct integer indexing (`s[i]`) is disallowed on `str` because UTF-8 is variable-width (1 to 4 bytes per USV), so O(1) character indexing is impossible.
- Range slicing (`&s[a..b]`) operates on **byte offsets** and panics at runtime if `a` or `b` does not fall on a UTF-8 character boundary (`!s.is_char_boundary(idx)`) or is out of bounds.
- Safe traversal uses explicit views: `.bytes()` (`u8`), `.chars()` (`char`), `.char_indices()` (`(usize, char)`), or external crates (`unicode-segmentation`) for Unicode extended grapheme clusters.

## 5. Practical Guidance for Spec-Gen and Systems Code

- Prefer `&str` over `&String` in public APIs to accept string literals, `String`, `Box<str>`, and substrings without allocation.
- Use `OsStr`/`OsString` for platform-native paths and environment strings (which may contain ill-formed UTF-16 on Windows or arbitrary non-UTF-8 bytes on Unix), and `CStr`/`CString` for NUL-terminated C FFI boundaries.
- When validating untrusted wire buffers, call `std::str::from_utf8` once at the boundary and pass `&str` internally to avoid redundant UTF-8 scans.
