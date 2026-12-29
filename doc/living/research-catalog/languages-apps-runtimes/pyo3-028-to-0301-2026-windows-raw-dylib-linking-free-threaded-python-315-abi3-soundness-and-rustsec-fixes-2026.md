# PyO3 0.28–0.30.1 (2026): Windows `raw-dylib` Linking, Free-Threaded Python 3.15 Concurrency, `abi3` Soundness, and RustSec Fixes

- **Category**: Languages, Apps & Runtimes — Rust FFI, Dynamic Linking & ABI Boundaries
- **Last Verified**: 2026-12-27
- **Primary Upstream**: [`PyO3/pyo3` Releases (`v0.28.2`–`v0.30.1`)](https://github.com/pyo3/pyo3/releases), [PyO3 `v0.30.1` Free-Threading Guide](https://pyo3.rs/v0.30.1/free-threading), [PyO3 Changelog](https://pyo3.rs/main/changelog)
- **Related Program**: Research Library (`#20785`), Rust FFI & DLL/ABI Engineering (`developing-today/code`)
- **Companion Catalog Entries**:
  - [`abi-cafe` and `libabigail` (`abidiff`): Cross-Compiler C ABI Verification for Rust, Zig, and Roc DLL Boundaries](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
  - [`rust-bindgen` 0.71–0.73.2 and `cbindgen` 0.28–0.29.3: Rust 2024, C23 ABI, and DLL FFI Soundness](./rust-bindgen-071-to-0732-and-cbindgen-028-to-0293-2025-2026-rust-2024-c23-abi-and-dll-ffi-soundness-2026.md)
  - [Diplomat 0.12–0.15: Zero-IDL Rust C-ABI FFI, Lifetimes, Kotlin, C++, Wasm, and ICU4X](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)
  - [UniFFI 0.32, `jni-parse-rs`, and Diplomat 0.17 Rust FFI (2026 Refresh)](./uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)
  - [`stabby` 72 and Rust ABI-Stable Plugin Boundaries](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md)
  - [ARM64EC and ARM64X Rust DLL ABI, FLS, and LLVM 22.1](./arm64ec-and-arm64x-rust-dll-abi-fls-and-llvm-221-2026.md)

## Executive Summary

Across `0.28.0` through `0.30.1` (February–October 2026), [**PyO3**](https://github.com/pyo3/pyo3/releases) reshaped three critical parts of the Rust-to-Python native extension boundary:

1. **Windows `raw-dylib` Linking (`0.29.0`–`0.29.3`)**: PyO3 switched Windows builds to Rust's `raw-dylib` linking (with an opt-out refined in `0.29.1` and `0.29.3`), eliminating import-library (`.lib`) discovery friction on Windows while surfacing real-world edge cases across alternative interpreters like GraalPy and PyPy.
2. **Free-Threaded Python (`0.28`–`0.30.1`)**: PyO3's concurrency model moved from GIL-centric locking (`GILProtected` removed) to explicit thread attachment (`Python::attach` / `Python::try_attach`), opt-in `gil_used = false`, and deadlock-safe mutex acquisition (`MutexExt::lock_py_attached`) around CPython global synchronization events—while keeping the hard constraint that **free-threaded extension modules cannot use the `abi3` limited API** ([Free-Threading Guide](https://pyo3.rs/v0.30.1/free-threading)).
3. **Security, Soundness & Tooling (`0.28.2`–`0.30.1`)**: `0.28.0` and `0.28.1` were yanked for an `abi3` native-type subclassing soundness bug (`0.28.2`), `0.29.0` patched two RustSec advisories (missing `Sync` bound on `PyCFunction::new_closure` and OOB reads in `BoundTupleIterator::nth_back` / `BoundListIterator::nth_back`), and `0.30.1` (Oct 13, 2026) confirmed Python `3.15.0` final testing, bumped MSRV to Rust `1.85`, dropped Python `3.8`, and refined `experimental-inspect` `.pyi` stub generation.

## Release Timeline (Feb – Oct 2026)

| Release               | Date                 | Key Verified Changes                                                                                                                                                                                                                                                                                                     |
| :-------------------- | :------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`0.28.2`**          | 2026-02-18           | Soundness fix for subclassing native types (e.g., `PyList`) with `abi3` targeting Python `3.12+` (`0.28.0`/`0.28.1` yanked); fixed `PyType_GetTypeDataSize` FFI def and `#[pyclass]` enum `__qualname__` ([Releases](https://github.com/pyo3/pyo3/releases)).                                                            |
| **`0.28.3`**          | 2026-04-02           | `Python::attach` and `Python::try_attach` now wait until the initializing thread finishes running `site.py` under `auto-initialize` ([Releases](https://github.com/pyo3/pyo3/releases)).                                                                                                                                 |
| **`0.29.0`**          | 2026-06-11           | Switched Windows linking to `raw-dylib`; introduced `experimental-inspect` type stub generation; fixed two RustSec vulnerabilities (missing `Sync` bound on `PyCFunction::new_closure`, OOB read in `BoundTupleIterator::nth_back` / `BoundListIterator::nth_back`) ([Releases](https://github.com/pyo3/pyo3/releases)). |
| **`0.29.1`–`0.29.3`** | 2026-06 – 2026-09-30 | Added/refined opt-out for Windows `raw-dylib` linking; fixed PyPy `3.11` `#[pyclass]` deletion crash, GraalPy `3.13` / CPython `3.15` build issues, and `#[pyclass]` internal memory leaks ([Releases](https://github.com/pyo3/pyo3/releases)).                                                                          |
| **`0.30.1`**          | 2026-10-13           | Re-release of `0.30.0` after CI security changes broke crates.io publish; confirmed testing on **Python `3.15.0` final**; dropped Python `3.8`; bumped MSRV to **Rust `1.85`**; refined `experimental-inspect` type stubs ([Releases](https://github.com/pyo3/pyo3/releases)).                                           |

## Deep Dive: Dynamic Linking, Free-Threading, and ABI Boundaries

### 1. Windows `raw-dylib` Linking (`0.29.0`–`0.29.3`)

Traditionally, building Rust extension modules against CPython on Windows required locating or generating a matching `python3XY.lib` (or `python3.lib` for `abi3`) import library at link time. Switching to Rust's `#[link(kind = "raw-dylib")]` in `0.29.0` lets `rustc` synthesize import tables directly without requiring local `.lib` stubs—reducing cross-compilation and CI friction. However, the subsequent `0.29.1` and `0.29.3` opt-out fixes demonstrate a recurring DLL boundary reality: non-standard Windows Python distributions (such as GraalPy on Windows or custom embedded interpreters) may still require falling back to traditional import-library linking.

### 2. Free-Threaded Python Concurrency & Global-Sync Deadlocks (`0.30.1`)

Under free-threaded CPython, holding a `Python<'py>` token no longer implies exclusive interpreter access—it only proves the current thread is **attached** to the runtime while other threads execute Python concurrently ([Free-Threading Guide](https://pyo3.rs/v0.30.1/free-threading)):

- **Opt-In Safety**: Modules declare thread-safety via `#[pymodule(gil_used = false)]` or `PyModule::gil_used`; `GILProtected` has been removed in favor of Rust's `Send`/`Sync` traits.
- **Global Synchronization Deadlock Trap**: Free-threaded CPython triggers stop-the-world global synchronization events during garbage collection, `sys.settrace` / `sys.setprofile`, `os.fork()`, and initial background-thread immortalization. If Rust code holds a standard `std::sync::Mutex` while attached and executes arbitrary Python code (or blocks waiting on another attached thread), the runtime can deadlock. PyO3 `0.30.1` mandates using **`MutexExt::lock_py_attached`** (detaching while waiting for the lock) or explicitly detaching long-running Rust work.
- **`abi3` Incompatibility**: Free-threaded builds **cannot** use the Python Limited API (`abi3`), meaning teams shipping wheels for both standard `abi3` and free-threaded CPython `3.13t`/`3.14t`/`3.15t` must maintain separate wheel-build matrices.

### 3. `abi3` Soundness & Type-Stub Generation

- **Subclassing `abi3` Native Types (`0.28.2`)**: Extending CPython built-in types like `PyList` across `abi3` boundaries requires exact struct layout and `PyType_GetTypeDataSize` accounting; the `0.28.0`/`0.28.1` yank underscores why `abi3` FFI upgrades should be pinned past patch-0 releases and checked against RustSec.
- **`experimental-inspect` (`0.29`–`0.30.1`)**: Introduces compiler-assisted `.pyi` stub generation from PyO3 metadata, reducing drift between Rust FFI signatures and Python static type checkers (`mypy`/`pyright`).

## FFI Boundary Comparison for `developing-today/code`

| Dimension                        | PyO3 `0.30.1`                                                   | UniFFI `0.32`                                          | Diplomat `0.17`                           |
| :------------------------------- | :-------------------------------------------------------------- | :----------------------------------------------------- | :---------------------------------------- |
| **Target Ecosystem**             | CPython `3.9`–`3.15`, PyPy `3.11`, GraalPy `3.13`               | Kotlin/Android, Swift, Python, Ruby                    | C, C++, Kotlin, JS/Wasm, Dart             |
| **ABI Mechanism**                | Direct CPython C API (`abi3` or per-minor; Windows `raw-dylib`) | C ABI + serialization buffer + scaffolding             | Zero-IDL C ABI with explicit lifetimes    |
| **Zero-Copy / Low Overhead**     | High (direct `PyObject` / buffer protocol access)               | Medium (FFI lifting/lowering)                          | High (opaque pointers, borrowed slices)   |
| **Free-Threaded / Multi-Target** | Free-threaded Python supported (no `abi3`)                      | Multi-language mobile + desktop from one Rust core     | Multi-language with Wasm & C++ ergonomics |
| **Best Fit in This Repo**        | High-throughput Python bindings for Rust tooling/ML/data crates | `id` Android (Kotlin) + Swift + shared mobile bindings | Zero-IDL C/Wasm/Kotlin library boundaries |

## Actionable Recommendations for `developing-today/code`

1. **Pin Minimum Floor to `pyo3 >= 0.30.1`**: Any Rust-to-Python tooling or benchmark harness in this repo should require `>= 0.30.1` (Rust `1.85+`, Python `3.9`–`3.15`) to inherit the `0.28.2` `abi3` soundness fix, the two `0.29.0` RustSec fixes, and the `0.29.3` Windows `raw-dylib` opt-out stability.
2. **Audit Locks Before Enabling `gil_used = false`**: Never flip `gil_used = false` on a PyO3 module until all shared mutexes crossing Python callbacks are audited and migrated to `MutexExt::lock_py_attached`, and plan a separate non-`abi3` CI wheel target for free-threaded Python.
3. **Keep UniFFI / Diplomat for Mobile & Multi-Language `id` Cores**: Use PyO3 strictly for Python-first native extensions; keep UniFFI/Diplomat for `id` Android/Kotlin/Swift/Wasm boundaries where CPython ABI coupling does not belong.

## Primary Sources

- [`PyO3/pyo3` GitHub Releases (`v0.28.2`–`v0.30.1`)](https://github.com/pyo3/pyo3/releases) — `0.28.2` `abi3` yank/soundness fix, `0.28.3` `site.py` attach fix, `0.29.0` RustSec fixes and Windows `raw-dylib` switch, `0.29.1`–`0.29.3` opt-out/PyPy/GraalPy fixes, `0.30.1` Python `3.15.0` final and Rust `1.85` MSRV.
- [PyO3 `v0.30.1` Free-Threading User Guide](https://pyo3.rs/v0.30.1/free-threading) — `gil_used = false`, `Python::attach`, global synchronization events, `MutexExt::lock_py_attached`, `GILProtected` removal, and `abi3` incompatibility.
- [PyO3 Changelog](https://pyo3.rs/main/changelog) — Release history and deprecation removals (`0.25`/`0.26` removals in `0.28`).
