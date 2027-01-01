# `maturin` `1.11`–`1.17.2` & `PyO3 0.30.1` (2025–2026): `PEP 803` `abi3t` Free-Threaded Wheels, Native `delocate`/`delvewheel`, `cdylib` vs. `bin` `abi3` Trap, and Zig Cross-Compilation for `developing-today/code`

- **Category**: Languages, Apps & Runtimes (`languages-apps-runtimes`, Research Library Lane 3)
- **Status**: `completed` (r2 deep-dive; strictly additive)
- **Last Researched**: `2026-12-31`
- **Next Refresh**: `2027-03-31`
- **Batch**: `research-library-lane3-b202-v1`
- **Refs**: `#20785`

---

## Executive Summary

Across **2025–2026**, **`PyO3/maturin` (`1.11`–`1.17.2`)** paired with **`PyO3 0.30.1`** (published `2026-10-14`, MIT/Apache-2.0) evolved from a thin `cargo` wheel wrapper into a self-contained, cross-platform Rust-to-Python packaging and ABI repair toolchain ([Maturin Changelog](https://www.maturin.rs/changelog.html), [PyO3 0.30.1 Building & Distribution](https://pyo3.rs/v0.30.1/building-and-distribution)). Four 2026 milestones directly affect ABI-boundary engineering in `developing-today/code`, **Launchpad**, **Super**, and **Fleet**:

1. **`PEP 803` `abi3t` Free-Threaded Stable ABI (`maturin >= 1.14.1`)**: A single wheel tagged `cp315-abi3.abi3t` runs on both GIL-enabled and free-threaded (`3.15t+`) CPython builds, eliminating the `platforms x Python-versions x GIL-modes` matrix explosion for Python `3.15+` ([py-free-threading `abi3t` guide](https://py-free-threading.github.io/abi3t/)).
2. **Built-in Rust Wheel Repair (`WheelRepairer`)**: `maturin` re-implemented macOS `delocate` (`#3114`) and Windows `delvewheel` (`#3116`) natively in Rust with `auditwheel` `Warn` mode defaults (`#3121`), removing fragile external Python repair scripts from CI.
3. **Android, RISC-V, and Zig Cross-Compilation Hardening (`1.11`–`1.17.2`)**: Added Android cross-compilation and wheel-tag fixes (`#3023`), native RISC-V CI runners (`#3408`), `cargo-zigbuild`/`cargo-xwin` upgrades (`#3228`), and Windows GNU Zig `.def` scoping + dotted-module initializer export fixes (`#3432`, `#3433`).
4. **The `cdylib` vs. `bin` `abi3` Trap (`PyO3/maturin#2893`)**: `maturin` silently ignores `abi3-py3XX` for `bin` crates that embed CPython, forcing per-version wheels unless the crate is structured as a `cdylib` extension plus a thin Python console-script entry point ([maturin#2893](https://github.com/PyO3/maturin/discussions/2893)).

---

## 1. Architecture & 2025–2026 Evolution

`maturin` acts as a PEP 517 build backend (`requires = ["maturin>=1.0,<2.0"]`, `build-backend = "maturin"`) supporting `pyo3`, `cffi`, `uniffi`, and standalone Rust `bin` bindings. Key architectural shifts through `1.17.2`:

| Capability                                    | Legacy Workflow (`maturin < 1.9`)                                                             | Modern 2026 Workflow (`maturin 1.14.1–1.17.2` + `PyO3 0.30.1`)                                                                                                        | Operational Impact                                                                   |
| :-------------------------------------------- | :-------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------- |
| **Extension Linking (`cargo test` breakage)** | Required Cargo `extension-module` feature in `Cargo.toml`, breaking `cargo test` & benchmarks | `maturin >= 1.9.4` sets `PYO3_BUILD_EXTENSION_MODULE` automatically during wheel builds                                                                               | `cargo test` links `libpython` cleanly without conditional Cargo feature hacks       |
| **Free-Threaded Stable ABI (`PEP 803`)**      | Separate version-specific `cp313t`/`cp314t` wheels per minor release                          | `pyo3 = { version = "0.30.1", features = ["abi3", "abi3t"] }` emits `cp315-abi3.abi3t` (`.abi3t.so` / `.pyd`)                                                         | One wheel serves both GIL and free-threaded CPython `3.15+` (requires `pip >= 26.1`) |
| **Shared-Library Wheel Repair**               | External `delocate` (macOS) and `delvewheel` (Windows) Python packages                        | Native Rust `WheelRepairer` (`#3112`, `#3114`, `#3116`) + `auditwheel` `Warn` default (`#3121`)                                                                       | Zero extra Python repair deps; deterministic `RECORD` sorting (`#2550`)              |
| **Type Stubs & Packaging Metadata**           | Manual `.pyi` authoring or third-party scripts; `maturin publish`                             | `maturin generate-stubs` (`#3115`, `pyo3-introspection 0.30`), `extension-layout = "top-level"` (`#3397`), `PEP 794` `import-names` (`#3390`), `uv publish` (`#3437`) | Built-in `.pyi` generation; `upload`/`publish` deprecated in favor of `uv publish`   |
| **Cross-Compilation (`--zig` / Android)**     | Docker `manylinux` containers required for Linux glibc floors; no Android wheel tags          | `--zig` (`cargo-zigbuild`), Windows GNU `.def` scoping (`#3433`), PPC64LE manylinux fix (`#3450`), Android wheel tags (`#3023`)                                       | Cross-build `manylinux` & Windows GNU extensions from a single Linux/macOS host      |

_Verification note_: All PR numbers, version floors, and feature behaviors are verified directly from the official Maturin Changelog, PyO3 `0.30.1` User Guide, and `py-free-threading` `abi3t` specification as of December 2026 ([maturin.rs/changelog.html](https://www.maturin.rs/changelog.html), [pyo3.rs/v0.30.1](https://pyo3.rs/v0.30.1/building-and-distribution), [py-free-threading.github.io/abi3t](https://py-free-threading.github.io/abi3t/)).

---

## 2. Deep Technical Trade-Offs & Failure Modes

### 2.1 `PEP 803` `abi3t` Three-Wheel Matrix (and Thread-Safety Reality)

In `PyO3 0.30.1` + `maturin >= 1.14.1` (`#3226`), enabling `features = ["abi3", "abi3t"]` lets one Cargo configuration produce a complete CPython compatibility matrix with just **three** wheel builds per platform:

1. **GIL `<= 3.14`**: Build with your minimum supported GIL Python (e.g., `3.10`) -> emits `cp310-abi3`.
2. **Free-threaded `3.14t`**: Build with a free-threaded `3.14t` interpreter -> emits version-specific `cp314t`.
3. **Unified `3.15+`**: Build with Python `3.15` -> emits `cp315-abi3.abi3t` (`SOABI_PLATFORM` included in `3.15` stable ABI filenames via `#3305`), recognized by `pip >= 26.1` for both GIL and free-threaded `3.15+`.

**Failure mode**: `abi3t` only stabilizes the C-ABI surface—it does **not** make Rust extensions thread-safe under free-threading. Extensions must still avoid shared mutable static state and release the GIL via `Python::detach` (`allow_threads` before `PyO3 0.26`) when fanning out work onto `rayon`.

### 2.2 The `cdylib` vs. `bin` Bridge `abi3` Trap (`PyO3/maturin#2893`)

Enabling `abi3-py310` in a Rust `bin` crate (an executable embedding CPython via `Python::initialize()`) is **silently ignored**: `src/build_orchestrator.rs:56` hardcodes `stable_abi` to `None` for the `Bin` variant, because an embedded-CPython binary links directly against a specific `libpython3.X` / `python3X.dll` at compile time ([maturin#2893](https://github.com/PyO3/maturin/discussions/2893)).

- **Mitigation**: If you need one universal wheel across Python versions, restructure the crate as a `cdylib` PyO3 extension module invoked by a thin `[project.scripts]` Python entry point. Only use `bin` bindings for pure-Rust CLIs (which link zero `libpython` symbols and emit `py3-none-<platform>` wheels) or accept a per-CPython wheel matrix.

### 2.3 `maturin develop` `VIRTUAL_ENV` Footgun & Security Floors

- **Silent wrong-venv install**: `maturin develop` installs directly into whatever `VIRTUAL_ENV` is exported in the shell—succeeding silently into an unrelated project's venv if `VIRTUAL_ENV` is stale ([organokov.com, Dec 2026](https://www.organokov.com/blog/rust-inside-python-pipeline)). Pair `maturin develop` with `uv` (`UV_PYTHON` propagated since `#3236`) or explicit `-i` interpreter flags.
- **Boundary overhead & batching**: Measured PyO3 FFI boundary overhead sits around `~230 ns` per call; crossing the boundary once per batch (reading NumPy buffers in place, detaching GIL, and running `rayon`) delivered `4.44 ms -> 0.73 ms` across 8 threads on 4,000 rows in December 2026 benchmarks ([organokov.com](https://www.organokov.com/blog/rust-inside-python-pipeline)).
- **Security & hygiene floor**: Pin `maturin >= 1.17.2` to pick up the `rustls` fix for `RUSTSEC-2026-0285` (`#3308`), concurrent `sdist` temporary-archive exclusion (`#3442`/`#3443`), and Windows GNU Zig `.def` export fixes (`#3432`/`#3433`). Note that `maturin` auto-installs a temporary Rust toolchain if none is found unless `MATURIN_NO_INSTALL_RUST=1` is set in hermetic Nix/CI environments (`#2421`).

---

## 3. Cross-Platform, Wasm, Android & Relevance to `developing-today/code`

- **Android & UniFFI Synergy**: `maturin` natively supports `uniffi` bindings alongside `pyo3` and added Android cross-compilation wheel tags in `1.11`–`1.12.4` (`#3023`). For **`id`** and **ROC Arcade**, this allows one Rust core crate to expose Kotlin/JNI via `uniffi` on Android and Python tooling/scripting bindings via `pyo3` + `maturin` on desktop/CI without duplicating FFI glue.
- **Windows DLL / Zig `.def` ABI Alignment**: `maturin 1.17.2`'s fixes for scoping Windows GNU Zig `.def` linker flags (`#3433`) and dotted-module initializer exports (`#3432`) directly complement our Windows PE/COFF `.def` import-lib workflows in Zig `0.16`–`0.17` and Rust `raw-dylib`.
- **Launchpad / Nix Hermetic CI**: Always set `MATURIN_NO_INSTALL_RUST=1` in Nix devshells/CI, use `maturin generate-stubs` to keep `.pyi` types in sync with `pyo3 0.30.1`, and hand off wheel publishing to `uv publish` (since `maturin publish` is deprecated).

---

## 4. Related Catalog Articles (Verified Siblings)

- [Windows PE/COFF DLL Dynamic Linking, `raw-dylib` (RFC 2627), and Zig `.def` ABI Boundaries](./windows-pe-coff-dll-dynamic-linking-dllmain-loader-lock-safe-search-order-rust-raw-dylib-rfc2627-and-zig-def-abi-boundaries-for-id-fleet-and-roc-2026.md)
- [UniFFI 0.32, `jni-parse-rs`, and Diplomat 0.17 Rust FFI (2026 Refresh)](./uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)
- [Zig 0.16.0 (2026): `Io` Interface, `io_uring`, ELF Linker, and DLL `.def` Import Libs](./zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md)
- [`wit-bindgen` 0.51–0.64: WASIp3 Async Rust, Zig, and Kotlin Component Bindings](./wit-bindgen-051-to-064-wasip3-async-rust-zig-and-kotlin-component-bindings-2026.md)
- [Trifecta Tech `zlib-rs` 0.6.7, `bzip2-rs`, and `libzstd-rs-sys`: Memory-Safe C-ABI Compression](./trifecta-tech-zlib-rs-067-bzip2-rs-and-libzstd-rs-sys-2025-2026-memory-safe-c-abi-compression-firefox-151-wasm-and-nix-r2-builds-2026.md)
- [Tauri 2 Cross-Platform Desktop & Android: Capability ACLs and Streaming IPC](./tauri-2-cross-platform-desktop-and-android-2025-2026-capability-acls-streaming-ipc-channels-and-iframe-security-caveats-2026.md)
