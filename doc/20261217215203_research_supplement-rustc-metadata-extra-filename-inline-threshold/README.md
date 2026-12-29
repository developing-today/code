# rustc Codegen Options: -C metadata, -C extra-filename, and -C inline-threshold

- **Track / Cells**: Track I (`I418`-`I420`)
- **Batch**: `21513-b317` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://doc.rust-lang.org/rustc/codegen-options/index.html>
- **Companion Source**: <https://doc.rust-lang.org/cargo/reference/build-cache.html>

## 1. `-C metadata`: Crate Disambiguation and Symbol Hashing

The `-C metadata=val` codegen option injects arbitrary disambiguation strings into the crate's Stable Crate ID (SVH / metadata hash):

- **Coexisting crate versions**: Allows multiple versions or feature configurations of the same crate name (for example, `serde` 1.0 built with different feature flags or Cargo profiles) to be linked into the same dependency graph without symbol collisions.
- **Repeatable input**: Passing `-C metadata=...` multiple times hashes all supplied values into the crate's identity and mangled symbol names, ensuring deterministic symbol separation across build graphs.

## 2. `-C extra-filename`: Output Artifact Naming

The `-C extra-filename=val` codegen option appends a suffix string to every output file emitted by `rustc` (such as `libfoo<val>.rlib`, `libfoo<val>.rmeta`, or `foo<val>`):

- **Artifact isolation in shared target directories**: Cargo combines `-C metadata=<hash>` with `-C extra-filename=-<hash>` so multiple compilations of the same crate (different features, targets, or profiles) can coexist cleanly inside a single `target/deps/` directory without overwriting each other.
- **Interaction with `--out-dir` and `-o`**: Applies when emitting artifacts into `--out-dir`; specifying an explicit output file path via `-o` overrides automatic filename construction.

## 3. `-C inline-threshold`: Tuning LLVM Inlining Heuristics

The `-C inline-threshold=val` codegen option passes an integer cost threshold to LLVM's inliner pass:

- **Cost/size trade-off**: Higher thresholds encourage more aggressive function inlining (potentially improving hot-path throughput at the expense of binary size and compile time), while lower thresholds (`0` or small integers) restrict non-`#[inline(always)]` inlining to shrink code size.
- **Default derivation**: When omitted, `rustc` derives the default inlining threshold from `-C opt-level` (for example, aggressive inlining at `opt-level=3`, size-constrained inlining at `opt-level=s` or `z`).

## 4. Relevance to Spec-Gen and Reproducible Build Systems

Custom build systems (Bazel, Buck2, Nix, Cargo wrappers) and compiler-flag specs should model:

- Pairing `-C metadata` and `-C extra-filename` consistently so crate hashes, mangled symbols, and `.rlib`/`.rmeta` filenames stay collision-free across diamond dependency graphs.
- Deterministic ordering and normalization of `-C metadata` inputs to preserve reproducible builds and remote cache hit rates.
- Scoping `-C inline-threshold` overrides to benchmarked release profiles so size-optimized (`s`/`z`) builds are not inadvertently bloated.
