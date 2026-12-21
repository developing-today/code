# `rustc` `--sysroot`, `--target`, and `--crate-name` Command-Line Arguments

- **Track / Cells**: Track I (`I439`, `I440`, `I441`)
- **Batch**: `21513-b333` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://doc.rust-lang.org/rustc/command-line-arguments.html

## 1. `--sysroot <path>` -- Standard Library Root Override

The sysroot is the directory where `rustc` looks for the crates bundled with the Rust distribution (such as `core`, `alloc`, `std`, and `proc_macro`) as well as host/target runtime libraries.

- By default, `rustc` derives the sysroot relative to the compiler executable path.
- Passing `--sysroot <path>` overrides that lookup root, which is essential in hermetic build systems (Bazel, Buck, Nix), custom standard-library builds (`build-std`), and cross-compilation toolchains where target `rlib` artifacts live outside the host toolchain prefix.
- Mismatches between the compiler version and the precompiled standard-library crates in the chosen sysroot cause metadata incompatibility errors at crate load time.

## 2. `--target <triple|spec.json>` -- Target Tuple Selection

`--target` selects the target architecture, vendor, operating system, and ABI tuple to compile for (for example, `x86_64-unknown-linux-gnu` or `aarch64-apple-darwin`), or a path to a custom JSON target specification file.

- Controls target pointer width, endianness, calling conventions, default linker flavor, and conditional compilation `cfg(target_*)` predicates.
- Requires the corresponding target standard library (or `#![no_std]` with a target `core` crate) to be present under the active sysroot's `lib/rustlib/<target>/lib` directory.

## 3. `--crate-name <name>` -- Explicit Crate Identifier

`--crate-name` tells `rustc` the canonical name of the crate being compiled, overriding the default stem derived from the root source file path.

- Must be a valid Rust ASCII identifier (hyphens from package names are normalized to underscores by Cargo before invoking `rustc`).
- Affects output artifact filenames, symbol mangling crate-name components, and metadata referenced by downstream crates via `--extern`.

## 4. Build-System Determinism Notes

1. Always pass `--crate-name` explicitly in non-Cargo build drivers so renaming or staging a root source file does not silently alter artifact names or symbol hashes.
2. Pin both `--target` and `--sysroot` together in cross-compilation rules to prevent accidental fallback to host libraries.
3. Pair `--sysroot` with `--remap-path-prefix` when reproducible debuginfo and panic paths are required across distinct build hosts.
