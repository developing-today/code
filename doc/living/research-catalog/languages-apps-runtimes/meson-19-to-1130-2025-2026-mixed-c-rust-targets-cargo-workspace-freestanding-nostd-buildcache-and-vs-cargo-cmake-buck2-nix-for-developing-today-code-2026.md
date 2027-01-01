# Meson (`1.9.0` → `1.13.0`, 2025–2026): Mixed C/Rust Targets, `rust.workspace()` Cargo Integration, `b_freestanding` `no_std` ABI & Comparison vs. Cargo, CMake, Buck2, and Nix

- **Catalog lane**: Languages, Apps & Runtimes (Lane 3)
- **Batch**: `research-library-lane3-b196-v1`
- **Status**: `r2` deep-dive reference (verified against `mesonbuild.com` `1.9.0`–`1.13.0` release notes and Rust module documentation as of December 2026)
- **Scope**: **The Meson Build System (`1.9.0` → `1.13.0`, released December 20, 2026)** — mixed Rust/C targets, `rust.workspace()` Cargo subproject resolution, Cargo-aligned Rust compiler profile keys, `b_freestanding=true` (`no_std`), `BuildCache`/`sccache` wrapper support, and cross-compilation ABI boundaries contrasted against [Meta Buck2 / Bazel / Cargo / `sccache`](./meta-buck2-2025-2026-rust-dice-incremental-engine-bxl-reindeer-reapi-nix-flake-and-vs-bazel-cargo-sccache-for-developing-today-code-2026.md), [`cargo-xwin` / CMake / Ninja](./cargo-xwin-021-to-0242-2026-rust-windows-msvc-cross-compilation-clang-cl-sysroot-cmake-ninja-and-vs-cargo-zigbuild-for-developing-today-code-2026.md), and [Android NDK `r28`–`r29` / `cargo-ndk`](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md) for **`developing-today/code`**, **`id`**, **`fleet`**, and **Nix**.

---

## 1. Executive Summary & Architectural Verdict

**Meson** (Apache-2.0, Ninja-backed build generator) has become the de facto standard build system for modern C/C++ Linux graphics, multimedia, and system stacks (Mesa/NVK, GStreamer `1.28`, Wayland, GLib, QEMU). Across **`1.9.0` → `1.13.0` (December 20, 2026)**, Meson aggressively closed the gap for **polyglot C + Rust codebases**: adding single-target mixed Rust/C builds (`1.9.0`), a `rust.workspace()` Cargo resolver (`1.11.0`), Cargo-aligned Rust compiler profile options (`1.13.0`), and native `BuildCache` compiler-wrapper recognition alongside `ccache` and `sccache` ([Meson `1.13.0` Release Notes, Dec 20, 2026](https://mesonbuild.com/Release-notes-for-1-13-0.html); [Meson `1.11.0` Release Notes, Apr 13, 2026](https://mesonbuild.com/Release-notes-for-1-11-0.html)).

For **`developing-today/code`**, **`id`**, **`fleet`**, and **Nix**:

1. **Keep Cargo + Nix Flakes (`cargo-ndk`, `cargo-xwin`) as our primary Rust/Roc monorepo build layer**: Meson's Cargo subproject integration explicitly remains **experimental/unstable**, and Rust-first workspaces have no reason to duplicate `Cargo.toml` graphs into `meson.build`.
2. **Prefer Meson over CMake/Autotools when wrapping or building C-first native dependencies in Nix**: Meson's declarative cross-files, clean `pkg-config` generation, deterministic out-of-tree builds (zero source-tree writes), and first-class Nixpkgs integration (`meson` + `ninja` hooks) make it far cleaner than Autotools or imperative CMake scripts for C/Rust hybrid upstream libraries (e.g., Mesa/NVK, GStreamer, Wayland).
3. **Use Meson's `rust_abi: 'c'` + `b_freestanding=true` pattern** whenever embedding `#[no_std]` Rust static libraries into C-first host toolchains.

---

## 2. 2025–2026 Release Trajectory (`1.9.0` → `1.13.0`)

| Release      | Date         | Key C/C++, Rust & Cross-Compilation Milestones                                                                                                                                                                                                                                                                                                                        |
| :----------- | :----------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`1.9.0`**  | 2025         | **Mixed Rust + non-Rust (C/C++) single targets** (when using `rustc` as the linker; previously required separate `static_library(..., rust_abi: 'c')` + `link_with`) ([Meson Rust Docs](https://mesonbuild.com/Rust.html))                                                                                                                                            |
| **`1.10.0`** | Dec 8, 2025  | Toplevel `Cargo.toml` / `Cargo.lock` parsing across all Rust targets (Cargo subprojects remain unstable) ([`1.10.0` Notes](https://mesonbuild.com/Release-notes-for-1-10-0.html))                                                                                                                                                                                     |
| **`1.11.0`** | Apr 13, 2026 | **`rust.workspace()` Cargo workspace object** (resolves features/dependencies from toplevel `Cargo.toml` & builds Cargo targets); `expected_fail` & `expected_exitcode`; `install_tag` for headers/manpages; `cygpath` POSIX path conversion for Windows `external_project`; `meson dist -j` ([`1.11.0` Notes](https://mesonbuild.com/Release-notes-for-1-11-0.html)) |
| **`1.12.0`** | Aug 10, 2026 | `dependency('atomic')` support on MSVC `>= 19.35.32124` (`c_std=c11+`); `CACHEDIR.TAG` support; `rust-project.json` IDE improvements ([`1.12.0` Notes](https://mesonbuild.com/Release-notes-for-1-12-0.html))                                                                                                                                                         |
| **`1.13.0`** | Dec 20, 2026 | **New Rust compiler options matching Cargo profile keys**; **`BuildCache`** compiler wrapper recognition (matching `ccache` & `sccache`); `1.14.0` in development ([`1.13.0` Notes](https://mesonbuild.com/Release-notes-for-1-13-0.html); [Release Notes Index](https://mesonbuild.com/Release-notes.html))                                                          |

---

## 3. Rust, `no_std` & C ABI Internals in Meson

- **Mixed Targets vs. `rust_abi: 'c'`**: Starting in `1.9.0`, Meson allows combining `.rs` and `.c` sources in a single build target if `rustc` acts as the linker; when a non-Rust linker is required (e.g., C/C++ host executables or Android NDK C++ linkers), teams still build a separate `static_library('rust_lib', 'lib.rs', rust_abi: 'c')` and `link_with` it into the C target ([Meson Rust Docs](https://mesonbuild.com/Rust.html)).
- **`#[no_std]` Static Libraries (`b_freestanding=true`)**: By default, Meson propagates `libstd` dependencies to executables linking a Rust `staticlib`. Passing `b_freestanding=true` informs Meson that the Rust `staticlib` is `#[no_std]`, stripping unnecessary `libstd` linker dependencies.
- **IDE & Linting (`rust-project.json` + `clippy-json`)**: Meson generates `rust-project.json` inside the build directory (never dirtying the source tree) and provides a `ninja clippy-json -C build` check target so `rust-analyzer` displays full borrow-checker and Clippy diagnostics in non-Cargo builds.
- **Known Limitations & Failure Modes**:
  - **Do not use `extern crate`**: Meson cannot track dependency edges created by `extern crate` statements until `rustc`'s `-Z binary-dep-depinfo` stabilizes; deleting a crate can leave stale `.rlib` artifacts linking until a clean rebuild. Require `rust_std=2018` or newer.
  - **Experimental Cargo Subprojects**: Even with `1.11.0`'s `rust.workspace()` object, Cargo subprojects remain explicitly marked experimental/unstable—making Meson unsuitable as a drop-in replacement for full Cargo workspaces with complex `build.rs` and proc-macro graphs.

---

## 4. Comparison Matrix: Meson `1.13` vs. Cargo vs. CMake vs. Buck2 / Bazel

| Dimension                           | Meson `1.13.0` (Apache-2.0)                                          | Cargo + Nix Flakes                                                     | CMake + Ninja                                      | Meta Buck2 / Bazel                                                                                                                                                                                       |
| :---------------------------------- | :------------------------------------------------------------------- | :--------------------------------------------------------------------- | :------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Primary Sweet Spot**              | **C/C++ + hybrid Rust** libraries (Mesa, GStreamer, Wayland)         | **Rust/Roc-first monorepos** & reproducible packaging                  | Legacy/cross-platform C++ & Android NDK CMakeLists | Massive polyglot monorepos with remote execution (REAPI)                                                                                                                                                 |
| **Rust Integration**                | Native `rustc` + `rust.workspace()` (Cargo subprojects experimental) | **First-class** (`Cargo.toml`, proc-macros, `cargo-ndk`, `cargo-xwin`) | External (`corrosion` / `ExternalProject` wrapper) | `reindeer` / `rules_rust` (high setup overhead)                                                                                                                                                          |
| **Cross-Compilation**               | Declarative INI cross-files + clean `pkg-config`                     | `rustup` targets + `cargo-ndk` / `cargo-xwin` / Nix `pkgsCross`        | Toolchain files (verbose, imperative)              | Platform/execution constraints (steep learning curve)                                                                                                                                                    |
| **Caching**                         | `ccache`, `sccache`, **`BuildCache`** (`1.13.0`)                     | Nix binary cache + `sccache`                                           | `ccache` / `sccache`                               | Built-in content-addressed remote cache (REAPI)                                                                                                                                                          |
| **Fit for `developing-today/code`** | **Best upstream C/Rust dependency build system** in Nix              | **Canonical workspace & CI build layer**                               | Only when upstream C/C++ libs mandate CMake        | Overkill unless monorepo outgrows Cargo + Nix ([sibling](./meta-buck2-2025-2026-rust-dice-incremental-engine-bxl-reindeer-reapi-nix-flake-and-vs-bazel-cargo-sccache-for-developing-today-code-2026.md)) |

---

## 5. Sources & References

1. [The Meson Build System — Release Notes Index](https://mesonbuild.com/Release-notes.html) — Verified `1.13.0` current release and `1.14.0` in development.
2. [Meson — Release Notes for `1.13.0` (Dec 20, 2026)](https://mesonbuild.com/Release-notes-for-1-13-0.html) — Verified `BuildCache` compiler wrapper recognition and new Rust compiler options matching Cargo profile keys.
3. [Meson — Release Notes for `1.12.0` (Aug 10, 2026)](https://mesonbuild.com/Release-notes-for-1-12-0.html) — Verified MSVC `>=19.35.32124` `dependency('atomic')`, `CACHEDIR.TAG`, and `rust-project.json` support.
4. [Meson — Release Notes for `1.11.0` (Apr 13, 2026)](https://mesonbuild.com/Release-notes-for-1-11-0.html) — Verified `rust.workspace()` Cargo workspace object, `expected_fail`/`expected_exitcode`, `install_tag`, `cygpath` for Windows `external_project`, and `meson dist -j`.
5. [Meson — Release Notes for `1.10.0` (Dec 8, 2025)](https://mesonbuild.com/Release-notes-for-1-10-0.html) — Verified toplevel `Cargo.toml`/`Cargo.lock` support and experimental Cargo subprojects status.
6. [Meson — Using Rust with Meson Documentation](https://mesonbuild.com/Rust.html) — Verified `1.9.0` mixed Rust/C targets, `b_freestanding=true` (`#[no_std]`), `clippy-json`, `rust-project.json`, and `extern crate` / `-Z binary-dep-depinfo` caveats.

### Related Sibling Catalog References

- [Meta Buck2 (2025–2026): Rust DICE Engine, BXL, Reindeer, REAPI & Nix Flake vs. Bazel, Cargo & `sccache`](./meta-buck2-2025-2026-rust-dice-incremental-engine-bxl-reindeer-reapi-nix-flake-and-vs-bazel-cargo-sccache-for-developing-today-code-2026.md)
- [`cargo-xwin` `0.21`–`0.24.2` (2026): Rust Windows MSVC Cross-Compilation, `clang-cl`, CMake/Ninja & `cargo-zigbuild`](./cargo-xwin-021-to-0242-2026-rust-windows-msvc-cross-compilation-clang-cl-sysroot-cmake-ninja-and-vs-cargo-zigbuild-for-developing-today-code-2026.md)
- [Android NDK `r28`–`r29` & `cargo-ndk 4.1.2` (2025–2026): Feb 2027 16 KB Enforcement & Rust `jniLibs`](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)
