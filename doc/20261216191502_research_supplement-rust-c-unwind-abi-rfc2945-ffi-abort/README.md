# Rust `extern "C-unwind"` ABI (RFC 2945 / Rust 1.71 & 1.81): Cross-FFI Unwinding vs. `extern "C"` Abort-on-Unwind

- **Track / Matrix Cells**: Track D (`D349`-`D351`)
- **Epic / Story Refs**: `developing-today/code#20785`, `#18437`, `#21513`
- **Batch**: `21513-b264` (`code-producer-seat`)
- **Primary Sources**:
  - Rust RFC 2945 ("C-unwind ABI"): https://github.com/rust-lang/rfcs/blob/master/text/2945-c-unwind-abi.md
  - Rust Tracking Issue #74990 ("C-unwind ABI", RFC 2945): https://github.com/rust-lang/rust/issues/74990
  - Rust Issue #123231 ("panic in a no-unwind function leads to not dropping local variables"): https://github.com/rust-lang/rust/issues/123231
  - Rust 1.81.0 Release Announcement (Abort on uncaught panics in `extern "C"`): https://www.reddit.com/r/rust/comments/1f9qbpv/announcing_rust_1810/

## 1. The Pre-RFC 2945 FFI Unwinding Problem

Historically, unwinding across an `extern "C"` FFI boundary in Rust was **Undefined Behavior (UB)** in both directions:

- A Rust panic unwinding out of a Rust `extern "C" fn` callback into C or C++ code triggered UB (often silently corrupting stacks or leaking C++ frames).
- A foreign exception (such as a C++ `throw` or Lua `lua_error` using C++ exceptions) unwinding through Rust frames declared via `extern "C"` blocks also triggered UB.

RFC 2945 resolved this ambiguity by cleanly separating **non-unwinding ABIs** from **unwinding-capable ABIs** across two milestones:

1. **Rust 1.71**: Stabilized the `extern "C-unwind"` ABI (along with `system-unwind`, `cdecl-unwind`, `stdcall-unwind`, `fastcall-unwind`, `vectorcall-unwind`, `thiscall-unwind`, `aapcs-unwind`, `win64-unwind`, and `sysv64-unwind`).
2. **Rust 1.81**: Changed uncaught Rust panics reaching an `extern "C"` (non-`-unwind`) function boundary from UB to a **guaranteed process abort**.

## 2. ABI Semantics Comparison

| FFI Declaration                                  | Rust Panic Exiting to Foreign Code                                                                                   | Foreign Exception Unwinding Through Rust                                                          | Intended Use Case                                                                              |
| ------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `extern "C" fn` (defined in Rust)                | **Aborts process** cleanly (since Rust 1.81; formerly UB)                                                            | N/A                                                                                               | Standard C callbacks, `no_unwind` ABI contracts, C libraries compiled without exception tables |
| `extern "C-unwind" fn` (defined in Rust)         | **Unwinds across FFI** (compatible with C++ / platform unwinder; caller must handle or re-enter Rust `catch_unwind`) | N/A                                                                                               | Callbacks invoked by C++ or foreign runtimes that propagate exceptions across stack frames     |
| `extern "C" { fn f(); }` (foreign import)        | N/A                                                                                                                  | **Undefined Behavior** if `f()` unwinds into Rust                                                 | Pure C functions that never throw or `longjmp`                                                 |
| `extern "C-unwind" { fn f(); }` (foreign import) | N/A                                                                                                                  | **Defined**: Rust runs `Drop` destructors on intermediate frames as the foreign exception unwinds | C++ functions, Lua C API compiled as C++, or C shims that rethrow Rust panics                  |

## 3. Critical Constraints and Edge Cases

1. **Foreign Exceptions Cannot Be Caught as Rust Panics**: Even with `extern "C-unwind"`, `std::panic::catch_unwind` is NOT guaranteed to catch a C++ `throw` exception, and a C++ `catch (...)` block must NOT catch and inspect a Rust panic payload as a C++ object. The defined pattern is **round-trip unwinding**:
   - Rust (`catch_unwind`) -> C++ (`extern "C-unwind"`) -> Rust callback (`extern "C-unwind" fn`, panics) -> unwinds through C++ (running C++ destructors) -> caught in outer Rust `catch_unwind`.
   - C++ (`try/catch`) -> Rust (`extern "C-unwind"`) -> C++ callback (throws) -> unwinds through Rust (running Rust `Drop` impls) -> caught in outer C++ `catch`.
2. **`longjmp` Is Still Undefined Behavior**: `C-unwind` relies on structured platform unwinding (Itanium DWARF `.eh_frame` on Unix, SEH on Windows). Calling C `longjmp` across Rust frames with pending `Drop` glue remains UB even under `extern "C-unwind"`.
3. **Destructors on Abort-at-Boundary**: When a panic hits a non-unwinding `extern "C" fn` boundary (Rust 1.81+), the compiler emits a `nounwind` abort pad; local variables inside the `extern "C" fn` are NOT guaranteed to have their `Drop` destructors executed before the abort (`rust#123231`). If cleanup is required before aborting or returning an error code, explicitly wrap the body in `std::panic::catch_unwind`.
4. **Function Pointer Type Safety**: `extern "C" fn()` and `extern "C-unwind" fn()` are **distinct types** in Rust's type system; you cannot silently coerce a potentially unwinding callback into a non-unwinding C function pointer slot.
   | FFI Declaration | Rust Panic Exiting to Foreign Code | Foreign Exception Unwinding Through Rust | Intended Use Case |
   | --- | --- | --- | --- |
   | `extern "C" fn` (defined in Rust) | **Aborts process** cleanly (since Rust 1.81; formerly UB) | N/A | Standard C callbacks, `no_unwind` ABI contracts, C libraries compiled without exception tables |
   | `extern "C-unwind" fn` (defined in Rust) | **Unwinds across FFI** (compatible with C++ / platform unwinder; caller must handle or re-enter Rust `catch_unwind`) | N/A | Callbacks invoked by C++ or foreign runtimes that propagate exceptions across stack frames |
   | `extern "C" { fn f(); }` (foreign import) | N/A | **Undefined Behavior** if `f()` unwinds into Rust | Pure C functions that never throw or `longjmp` |
   | `extern "C-unwind" { fn f(); }` (foreign import) | N/A | **Defined**: Rust runs `Drop` destructors on intermediate frames as the foreign exception unwinds | C++ functions, Lua C API compiled as C++, or C shims that rethrow Rust panics |
