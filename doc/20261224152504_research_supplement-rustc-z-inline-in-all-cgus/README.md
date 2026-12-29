# Research Supplement: `rustc -Z inline-in-all-cgus`

- **Batch / Cells**: `21513-b637` (Track I: `I841-I843`)
- **Primary Sources**:
  - Rust Compiler Tracking Issue #45320, _Enable multiple CGUs in release mode by default_ -- https://github.com/rust-lang/rust/issues/45320
  - Rust Internals, _ThinLTO and `-Z inline-in-all-cgus=no` benchmarking_ -- https://internals.rust-lang.org/t/help-test-out-thinlto/6017
  - Rust Standard Library Developers Guide, _When to `#[inline]`_ -- https://std-dev-guide.rust-lang.org/policy/inline.html
  - Nicholas Nethercote, _Back-end parallelism in the Rust compiler_ -- https://nnethercote.github.io/2023/07/11/back-end-parallelism-in-the-rust-compiler.html
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Flag Semantics and CGU Partitioning Model

In non-incremental builds, `rustc` partitions a crate's monomorphized items into multiple **Codegen Units (CGUs)** (up to 16 by default) so LLVM can optimize and emit object files in parallel across threads. Because LLVM optimizes each CGU independently (unless LTO is enabled), functions placed in one CGU cannot be inlined into callers in another CGU without duplication or cross-CGU LTO.

The unstable flag `-Z inline-in-all-cgus[=yes|no]` controls whether `rustc` copies `#[inline]`-annotated items into **every** CGU that references them:

- **`-Z inline-in-all-cgus=yes`**: Monomorphized `#[inline]` items are emitted (with internal/linkonce linkage) into each referencing CGU. If all 16 CGUs call an `#[inline]` item, each CGU receives its own copy so LLVM can inline it locally without ThinLTO.
- **`-Z inline-in-all-cgus=no`**: `#[inline]` items are emitted into a single CGU; other CGUs reference them as external symbols, deferring cross-CGU inlining to ThinLTO (`-C lto=thin`) or paying a direct function call cost when LTO is disabled.

## 2. Empirical Trade-Offs (Compile Time, Runtime, Binary Size)

Historical compiler benchmarks during the rollout of multi-CGU release builds (`rust-lang/rust#45320`) established three coupled trade-offs:

1. **Runtime Performance**: Without LTO, `-Z inline-in-all-cgus=no` prevents LLVM from inlining `#[inline]` helpers across CGU boundaries, causing sharp regressions on tight loops (e.g., `misc::reverse_suffix_no_quadratic` slowed down ~2x when restricted to one CGU without compensating LTO).
2. **Compile Time and Memory**: Duplicating large `#[inline]` functions into up to 16 CGUs increases LLVM IR volume, peak memory usage, and duplicate optimization work, though in release mode with ThinLTO it can still be faster overall when it eliminates cross-module import overhead.
3. **Code Size & CGU Balancing**: Because `rustc` merges CGUs before placing inlined copies, heavy `#[inline]` usage can skew final CGU sizes and inflate object/binary size if copies are not fully inlined and discarded.

## 3. Engineering Guidance

- **Library authors**: Apply `#[inline]` selectively to small, public, non-generic functions (generic functions are already instantiated in downstream crates); avoid `#[inline]` on large bodies to prevent CGU duplication bloat.
- **Release tuning**: Prefer `-C codegen-units=1` or `-C lto=thin` for production release profiles rather than relying on unstable `-Z inline-in-all-cgus` overrides, reserving `-Z inline-in-all-cgus=no` for compiler/CGU-bloat profiling and benchmarking.
  - Rust Compiler Tracking Issue #45320, _Enable multiple CGUs in release mode by default_ -- https://github.com/rust-lang/rust/issues/45320
  - Rust Internals, _ThinLTO and `-Z inline-in-all-cgus=no` benchmarking_ -- https://internals.rust-lang.org/t/help-test-out-thinlto/6017
  - Rust Standard Library Developers Guide, _When to `#[inline]`_ -- https://std-dev-guide.rust-lang.org/policy/inline.html
  - Nicholas Nethercote, _Back-end parallelism in the Rust compiler_ -- https://nnethercote.github.io/2023/07/11/back-end-parallelism-in-the-rust-compiler.html
