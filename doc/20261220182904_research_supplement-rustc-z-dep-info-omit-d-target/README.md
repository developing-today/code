# Research Supplement: `rustc -Z dep-info-omit-d-target`

- **Batch / Seat**: `21513-b454` (`code-producer-seat`)
- **Cells**: `I601-I603` (Track I -- rustc Unstable Compiler Flags)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [The Rust Unstable Book: dep-info-omit-d-target](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/dep-info-omit-d-target.html)

## 1. Behavior & Build-System Interoperability

When `rustc --emit=dep-info` writes a Makefile-format `.d` dependency file, by default (`dep-info-omit-d-target=no`) it lists both the compiled output target and the `.d` depfile itself as targets depending on the input source files.

Passing `-Z dep-info-omit-d-target` omits the `.d` dep-info file itself as a target in the generated dep-info output:

- **Why Ninja / GN builds require it**: Build systems such as Ninja (used by Chromium's GN Rust rules) expect a `.d` depfile to declare dependencies only for the primary compiled output artifact. Emitting a second target rule for the `.d` file itself causes Ninja depfile parser rejections or spurious multi-target warnings.
- **Compiler-internal status**: Like other build-integration `-Z` flags, the Unstable Book notes that `dep-info-omit-d-target` has no public tracking issue and is marked as internal to compiler/build-system integration.

## 2. Engineering Takeaways for `developing-today/code`

- When integrating `rustc` with external build graphs (Ninja, GN, Bazel, Nix), verify exact `.d` depfile target conventions so emitted dependency graphs match the build runner's single-target parser expectations.
- Prefer explicit flags controlling generated metadata format rather than post-processing `.d` files with brittle regex scripts.
