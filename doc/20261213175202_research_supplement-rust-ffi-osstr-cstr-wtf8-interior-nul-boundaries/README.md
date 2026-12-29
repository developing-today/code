# Research Supplement: Rust `std::ffi` -- `OsStr`/`OsString` & `CStr`/`CString` Boundaries

- **Batch**: `21513-b120` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D157`-`D159`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes platform-string and C-ABI string boundary invariants, encoding differences across Unix and Windows, and pointer-lifetime pitfalls from [`std::ffi` -- Rust Standard Library](https://doc.rust-lang.org/std/ffi/index.html), [`std::ffi::CString`](https://doc.rust-lang.org/std/ffi/struct.CString.html), and [`std::ffi::OsString`](https://doc.rust-lang.org/std/ffi/struct.OsString.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `OsString` / `OsStr`: Lossless OS Interop

- **Platform Encoding Gap**: Rust `String`/`&str` are guaranteed valid UTF-8 (and MAY contain interior NUL bytes). By contrast, Unix OS strings are arbitrary non-zero byte sequences (not necessarily valid UTF-8), and Windows OS strings are arbitrary 16-bit sequences (potentially unpaired UTF-16 surrogates).
- **Internal Representation & Conversions**: `OsString` and `OsStr` losslessly bridge Rust strings and platform strings -- stored as 8-bit sequences on Unix and a less-strict UTF-8 superset on Windows -- and are **not NUL-terminated**.
  - On Unix, `std::os::unix::ffi::OsStrExt` provides `as_bytes` / `from_bytes` (`OsStringExt::into_vec` / `from_vec`).
  - On Windows, `std::os::windows::ffi::OsStrExt` provides `encode_wide` (`OsStringExt::from_wide`) for lossless `u16` conversion.
  - Cross-platform `OsStr::as_encoded_bytes` / `from_encoded_bytes_unchecked` expose the opaque UTF-8-superset byte representation for safe prefix/suffix splitting without assuming UTF-8.

### 2.2 `CString` / `CStr`: C ABI & Interior NUL Rejection

- **NUL-Terminated C Strings**: `CString` (owned) and `CStr` (borrowed) represent C-compatible byte sequences terminated by a single trailing `0` byte with **no interior NUL bytes**.
- **Interior NUL Checking (`NulError`)**: `CString::new` appends the trailing NUL and returns `Err(NulError)` (exposing `nul_position()`) if the input contains any interior `0` byte.
- **Pointer Lifetime Trap**: Calling `CString::new("hi")?.as_ptr()` without binding the `CString` to a local variable drops the temporary `CString` at the end of the statement, leaving a **dangling `*const c_char`** before the `extern "C"` call executes.

## 3. Architecture & Operational Guardrails

| Hazard                                                            | Root Cause                                                                                                               | Guardrail                                                                                                     |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------- |
| Use-after-free dangling pointer in C FFI call                     | Writing `let ptr = CString::new(s)?.as_ptr();` where the temporary `CString` drops immediately                           | Bind `let c_str = CString::new(s)?;` in a local variable that outlives the entire `unsafe` C call             |
| Panics or data loss on non-UTF-8 filenames or env vars            | Converting paths or `env::var_os` values via `.to_str().unwrap()` or `.to_string_lossy()` before passing back to OS APIs | Keep filesystem paths and OS arguments in `PathBuf`/`OsString` end-to-end; convert to `&str` only for display |
| Passing `OsStr` directly to a C syscall expecting NUL termination | Assuming `OsStr` is NUL-terminated                                                                                       | Convert via `CString::new(os_str.as_bytes())` on Unix (or append `0u16` to `encode_wide()` on Windows)        |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`std::ffi` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/ffi/index.html)
- [`std::ffi::CString` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/ffi/struct.CString.html)
- [`std::ffi::OsString` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/ffi/struct.OsString.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Use-after-free dangling pointer in C FFI call | Writing `let ptr = CString::new(s)?.as_ptr();` where the temporary `CString` drops immediately | Bind `let c_str = CString::new(s)?;` in a local variable that outlives the entire `unsafe` C call |
  | Panics or data loss on non-UTF-8 filenames or env vars | Converting paths or `env::var_os` values via `.to_str().unwrap()` or `.to_string_lossy()` before passing back to OS APIs | Keep filesystem paths and OS arguments in `PathBuf`/`OsString` end-to-end; convert to `&str` only for display |
  | Passing `OsStr` directly to a C syscall expecting NUL termination | Assuming `OsStr` is NUL-terminated | Convert via `CString::new(os_str.as_bytes())` on Unix (or append `0u16` to `encode_wide()` on Windows) |
