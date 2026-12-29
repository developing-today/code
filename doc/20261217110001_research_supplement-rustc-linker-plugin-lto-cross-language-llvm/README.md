# `rustc` `-C linker-plugin-lto`: Cross-Language LLVM Link-Time Optimization

- **Batch**: `21513-b295` (`Track I`, cells `I388`-`I390`)
- **Primary Sources**:
  - [Linker-plugin-based LTO -- The rustc book](https://doc.rust-lang.org/rustc/linker-plugin-lto.html)
  - [Profiles (`lto`) -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/profiles.html)

## 1. Cross-Language LTO Modes & Bitcode Emission (I388)

Standard Cargo `lto` (`true`/`"fat"`, `"thin"`, `false`, `"off"`) optimizes across Rust crates, but cross-language optimization across Rust and Clang-compiled C/C++ (or LLVM `flang` Fortran) requires `-C linker-plugin-lto` via `RUSTFLAGS`:

- **Two primary workflows**:
  1. **Rust `staticlib` consumed by a C/C++ binary**: Build the Rust static library with `RUSTFLAGS="-Clinker-plugin-lto" cargo build --release`, compile C/C++ objects with `clang -flto=thin` (or `-flto`), and link using an LLVM-aware linker (`clang -flto=thin -fuse-ld=lld`).
  2. **C/C++ static library consumed by a Rust binary**: Compile C/C++ objects with `-flto=thin`, archive into `lib*.a`, and link via `RUSTFLAGS="-Clinker-plugin-lto -Clinker=clang -Clink-arg=-fuse-ld=lld" cargo build --release`.
- **Non-LLD linkers**: When using a linker other than LLD (such as GNU `ld`/`gold`), pass the LLVM linker plugin explicitly via `-Clinker-plugin-lto="/path/to/LLVMgold.so"`.

## 2. LLVM Version Alignment & Platform Constraints (I389)

- **Bitcode compatibility**: Because linker-plugin LTO passes LLVM IR bitcode between `rustc` and `clang`/`flang`, the LLVM major version embedded in `rustc` (inspectable via `rustc -vV`) must match a compatible Clang/LLD version.
- **Windows MSVC / proc-macro caveat**: On Windows-like targets (`x86_64-pc-windows-msvc` with `clang-cl` and `lld-link`), linker-plugin LTO is unsupported alongside `-C prefer-dynamic` (which affects proc-macros), and setting `-Clinker=lld-link` in `RUSTFLAGS` avoids issues with nested Cargo invocations.

## 3. Cargo Profile Interaction & Operational Takeaways (I390)

- Cargo does not yet expose cross-language `linker-plugin-lto` natively in `Cargo.toml` profiles; it is enabled through `RUSTFLAGS`.
- **Engineering takeaways for `developing-today/code`**:
  - Pin compatible `rustc` and `clang`/`lld` LLVM versions in CI/Nix toolchains whenever enabling `-C linker-plugin-lto` across FFI boundaries.
  - Measure binary size and hot-path inlining gains across C/Rust FFI boundaries against increased link times before enabling globally in release profiles.

Refs #21513
Refs #18437
Refs #20785
