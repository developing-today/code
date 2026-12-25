# Research Supplement: `rustc -Z binary-dep-depinfo`

- **Batch / Seat**: `21513-b452` (`code-producer-seat`)
- **Cells**: `I598-I600` (Track I -- rustc Unstable Compiler Flags)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [The Rust Unstable Book: binary-dep-depinfo](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/binary-dep-depinfo.html) and [The Cargo Book: Unstable Features](https://doc.rust-lang.org/cargo/reference/unstable.html)

## 1. Purpose & Build-Graph Semantics

By default, `rustc --emit=dep-info` records source files read during compilation, which omits pre-compiled binary dependencies (`.rlib`, `.rmeta`, `.so`/`.dylib` artifacts). Passing `-Z binary-dep-depinfo` instructs `rustc` (and Cargo when `-Z binary-dep-depinfo` is forwarded) to include binary dependency paths in the emitted `.d` dep-info file.

- **Compiler-internal status**: The Unstable Book notes that `binary-dep-depinfo` has no public stabilization tracking issue and is primarily intended for compiler/bootstrap tooling rather than general end-user reliance.
- **Primary use case**: Bootstrapping `rustc` and the standard library, where crates have implicit binary dependencies (such as sysroot `libstd` artifacts) that Cargo's standard source-file fingerprinting would otherwise miss when deciding whether to rebuild.

## 2. Incremental Change Detection Implications

- When Cargo parses dep-info files containing binary dependency entries, modifying or replacing an upstream binary artifact invalidates downstream fingerprints and triggers an accurate rebuild.
- Recording binary inputs in dep-info shifts change detection from implicit toolchain assumptions to explicit artifact-level dependency edges.

## 3. Engineering Takeaways for `developing-today/code`

- Ensure build and cache-invalidation manifests track **both source inputs and prebuilt binary/sysroot artifacts** whenever hermetic or incremental rebuilds cross toolchain boundaries.
- Treat compiler-internal `-Z` flags without tracking issues as bootstrap-only mechanisms rather than stable user-facing CLI contracts.
