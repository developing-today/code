# Research Supplement: `rustc --print` -- Compiler Introspection (`cfg`, `sysroot`, `target-list`, `native-static-libs`)

- **Batch**: `21513-b164` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I214`-`I216`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Print Options - The `rustc` Book](https://doc.rust-lang.org/rustc/command-line-arguments/print-options.html), covering how `rustc --print <KIND>` exposes authoritative compiler metadata -- active `cfg` predicates, supported target triples, toolchain `sysroot` paths, and required `native-static-libs` -- for build scripts, CI diagnostics, and FFI linkers.

## 2. Discovering Active `cfg` Predicates & Supported Targets (`I214`)

- **`rustc --print cfg`**: Prints the exact set of active compile-time `cfg(...)` flags for the current host or specified `--target` (including `debug_assertions`, `panic`, `target_arch`, `target_os`, `target_env`, and enabled `target_feature` entries). Running `rustc --print cfg` is the fastest way to verify why a conditional `#[cfg(...)]` block compiled or was skipped.
- **`rustc --print target-list`**: Emits the full list of built-in target triples recognized by the active `rustc` toolchain, allowing CI scripts to validate cross-compilation target names before invoking `rustup target add` or custom target JSON specs.

## 3. Toolchain `sysroot` Discovery (`I215`)

- **`rustc --print sysroot`**: Prints the absolute path to the active toolchain's `sysroot` (for example, under a `rustup` stable toolchain directory). External tools, custom `rustc` drivers, clippy/miri wrappers, and Nix/Bazel build rules rely on `--print sysroot` to locate standard-library rlibs and host shared libraries without hardcoding `~/.rustup` paths.

## 4. FFI Static Linking with `--print native-static-libs` (`I216`)

- **Exact linker flags for `staticlib` crates**: When compiling a Rust `staticlib` (`--crate-type staticlib`) to link into a C, C++, or Swift binary, `rustc --print native-static-libs` emits a diagnostic note beginning with the stable prefix `native-static-libs:` listing the platform-specific native libraries (such as `-lgcc_s`, `-lutil`, `-lrt`, `-lpthread`, `-lm`, `-ldl`, `-lc` on Linux) that the external linker must pass.
- **Automation-friendly prefix**: Because the note always starts with `native-static-libs:`, build systems (CMake, Meson, Bazel, Make) can extract the exact platform link flags from stderr without guessing OS-specific runtime dependencies.

## 5. Actionable Engineering & Build Takeaways

1. **Query `rustc --print cfg --target <triple>` when debugging `#[cfg]` mismatches**: Never guess `target_feature` or `panic` defaults across targets.
2. **Use `rustc --print sysroot` instead of hardcoding rustup paths**: Keeps custom lints, coverage tools, and Nix/CI wrappers portable across toolchains.
3. **Extract `native-static-libs:` automatically in FFI builds**: Avoid brittle hardcoded C-linker flag lists when embedding Rust `staticlib` artifacts.

## 6. References

- [Print Options - The `rustc` Book](https://doc.rust-lang.org/rustc/command-line-arguments/print-options.html)
