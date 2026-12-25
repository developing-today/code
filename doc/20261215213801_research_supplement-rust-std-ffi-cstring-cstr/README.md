# Rust `std::ffi::CString` and `CStr` FFI Ownership & Safety

- **Batch**: `21513-b224` (`offset-producer-seat`, Track D `D295`-`D297`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: Rust Standard Library Documentation, _`std::ffi::CString`_ (`https://doc.rust-lang.org/std/ffi/struct.CString.html`)

## 1. Type Invariants and Ownership Pair

`CString` is to `&CStr` as `String` is to `&str`: `CString` is an owned, heap-allocated, nul-terminated C-compatible byte buffer, whereas `&CStr` is a borrowed view of a nul-terminated C string. Every valid `CString` statically guarantees:

1. No interior `0` (nul) bytes anywhere in the payload.
2. Exactly one trailing `0` (nul) terminator byte at the end.

`CString::new<T: Into<Vec<u8>>>(t)` scans the input for interior nul bytes and returns `Err(NulError)` (carrying both the original bytes and the offending index) if any interior `0` is present; otherwise it appends the trailing `�`. Since Rust 1.77, `c"literal"` literals construct `&'static CStr` at compile time (`CString::from(c"Text")`).

## 2. Borrowing Across FFI (`as_ptr`) and the Temporary-Drop Footgun

`CString` derefs to `CStr`, exposing `as_ptr(&self) -> *const c_char`. Two critical safety rules govern `as_ptr()`:

- **Read-only**: Writing through the `*const c_char` returned by `as_ptr()` is immediate undefined behavior.
- **No lifetime propagation on raw pointers**: Calling `CString::new(...).unwrap().as_ptr()` inside a `let ptr = ...;` statement drops the temporary `CString` at the semicolon, leaving `ptr` dangling before the FFI call executes. Always bind the `CString` to a named local variable that outlives the raw pointer's last use.

## 3. Transferring Ownership (`into_raw` and `from_raw`)

When Rust transfers ownership of a string buffer to C code, `CString::into_raw(self) -> *mut c_char` consumes the `CString` without running its destructor. Reclaiming it requires `unsafe { CString::from_raw(ptr) }` under strict invariants:

| Invariant                                                                                        | Violation Consequence                                                                  |
| ------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------- |
| Pointer must originate from `CString::into_raw`                                                  | Calling `from_raw` on C `malloc` memory causes allocator corruption / UB               |
| Must be freed by Rust via `CString::from_raw`, never C `free()`                                  | Cross-allocator mismatch / UB; omitting `from_raw` leaks memory                        |
| C code must not alter the string length (inserting an interior nul or removing the trailing nul) | `from_raw` recomputes length via `strlen`, causing mismatched deallocation layout / UB |

To borrow a foreign-allocated C string without taking ownership, use `unsafe { CStr::from_ptr(ptr) }` and convert via `to_str()` or `to_string_lossy()`.

## 4. Byte Conversion Helpers

- `into_bytes()` / `as_bytes()`: Omit the trailing nul byte.
- `into_bytes_with_nul()` / `as_bytes_with_nul()`: Retain the trailing nul byte.
- `from_vec_with_nul(v)`: Validates both a single trailing nul and absence of interior nuls, returning `FromVecWithNulError` on mismatch.
