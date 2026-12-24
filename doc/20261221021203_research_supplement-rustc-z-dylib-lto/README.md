# Research Supplement: `rustc -Z dylib-lto` (I622-I624)

- **Batch / Track**: `21513-b470` / Track I (`I622-I624`)
- **Primary Sources**:
  - The Rust Unstable Book: `dylib-lto` (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/dylib-lto.html`)
  - Rust Compiler Performance Engineering: Speeding up the Rust compiler without changing its code (`https://kobzol.github.io/rust/rustc/2022/10/27/speeding-rustc-without-changing-its-code.html`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

Standard Rust builds disallow cross-crate Link-Time Optimization (LTO) on `dylib` crate targets because a Rust `dylib` must retain dynamic-linking metadata and exported Rust ABI symbols for downstream Rust crates.

The unstable compiler flag **`-Z dylib-lto`** lifts this restriction, enabling LTO for the `dylib` crate type. Its primary production consumer is building `rustc` itself -- specifically optimizing **`librustc_driver.so`** with ThinLTO across internal compiler crates in official release pipelines.

## 2. LTO Modes and Build-Pipeline Trade-Offs

| Mode                                                 | Scope                                                   | Characteristics                                                                                                              |
| ---------------------------------------------------- | ------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| Crate-local ThinLTO                                  | Within one crate's codegen units                        | Default for release builds; fast incremental/parallel builds                                                                 |
| Cross-crate ThinLTO (`-Z dylib-lto` + `-C lto=thin`) | Across statically linked upstream crates into a `dylib` | Delivers cross-crate inlining and dead-code elimination without requiring `lld` linker-plugin LTO                            |
| Fat LTO (`-C lto=fat`)                               | Whole-program monolithic LLVM module                    | Marginally better optimization in theory, but substantially slower CI build times for large graphs like `librustc_driver.so` |

### Why `-Z dylib-lto` Over Linker-Plugin LTO (`#101524`)

In `rustc` build-pipeline benchmarks, linker-plugin LTO required `lld` (limiting portability outside Linux) and did not show meaningful performance gains over `-Z dylib-lto` ThinLTO, while `-Z dylib-lto` works directly inside `rustc`'s LLVM LTO pipeline across platforms.

## 3. Specification and Design Implications for `developing-today/code`

1. **Nightly-Only Boundary**: `-Z dylib-lto` is an internal/unstable optimization knob tailored to `librustc_driver.so`; stable downstream workspaces should rely on `cdylib` / `bin` LTO rather than `dylib` LTO.
2. **ThinLTO Default for Large Graphs**: When specifying release optimization profiles for multi-crate Rust binaries, prefer ThinLTO over Fat LTO unless benchmarks prove the extra link time pays off.
