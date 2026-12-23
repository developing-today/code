# rustc `-C symbol-mangling-version` Codegen Option Research Supplement

- **Batch**: `21513-b495` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I655-I657`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [The rustc book -- Codegen Options (`symbol-mangling-version`)](https://doc.rust-lang.org/rustc/codegen-options/index.html)

## 1. Overview & Supported Versions

The `rustc` codegen option `-C symbol-mangling-version=<version>` controls how the compiler encodes Rust item paths, generic parameters, trait implementations, and crate disambiguators into linker symbol names:

- **`legacy`**: The historical Rust mangling scheme modeled loosely on Itanium C++ ABI `_ZN...E` prefixes with a trailing 16-hex-digit hash. It drops generic type argument details and can produce ambiguous or lossy demangled names.
- **`v0`** (RFC 2603): The modern Rust-native mangling format prefixed with `_R`. It losslessly encodes generic type/const arguments, crate disambiguators, impl blocks, closures, and Unicode identifiers using Punycode, while remaining strictly ASCII in the object file.

## 2. Tooling & Debugger Interoperability

- **Debugger version floor**: As documented in the `rustc-dev-guide`, `v0` symbol mangling requires modern debugger support (for example, GDB 10.2+ or LLDB with Rust v0 demangler support) to display human-readable frames without falling back to raw `_R...` names.
- **Coverage & profiling**: Instrumentation workflows (such as `-C instrument-coverage`) interact with the active mangling format; the rustc book notes that `-C symbol-mangling-version=legacy` can be explicitly passed when older external demanglers or profilers cannot parse `v0` symbols.
- **Rustc bootstrap**: Compiler developers building `rustc` itself use `rust.new-symbol-mangling = false` in `bootstrap.toml` when targeting older GDB toolchains.

## 3. Binary Size & Build Reproducibility Notes

1. **Symbol clarity vs. length**: Because `v0` encodes full generic instantiations, deeply nested iterator/future types can yield longer raw symbol names than `legacy`, though back-reference compression in RFC 2603 mitigates repeated path segments.
2. **Deterministic crate disambiguators**: Both schemes include crate metadata hashes so identically named functions from two semver-incompatible versions of the same dependency never collide in the linker namespace.
3. **FFI boundaries**: `#[no_mangle]` and `#[export_name = "..."]` bypass the selected mangling version entirely; ABI-facing C symbols are unaffected by `-C symbol-mangling-version`.

## 4. References

- The rustc book, Codegen Options (`symbol-mangling-version`): https://doc.rust-lang.org/rustc/codegen-options/index.html
- The rustc book, Instrumentation-based Code Coverage: https://doc.rust-lang.org/rustc/instrument-coverage.html
- Rustc Dev Guide, Debugging the compiler: https://rustc-dev-guide.rust-lang.org/compiler-debugging.html
