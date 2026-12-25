# `Miri`, `Tree Borrows`, and `BorrowSanitizer` (`BSan`, 2025–2026): Rust Aliasing Provenance & Cross-Language FFI UB Detection

- **Status**: `r2` (Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [miri-tree-borrows-and-borrowsanitizer-ci-gate-for-rust-zig-ffi.md](./miri-tree-borrows-and-borrowsanitizer-ci-gate-for-rust-zig-ffi.md)
  - [../topics-concepts/rust-zig-cdylib-ffi-uniffi-abi-boundaries.md](../topics-concepts/rust-zig-cdylib-ffi-uniffi-abi-boundaries.md)
  - [rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md](./rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md)

## 1. Architecture: From `Stacked Borrows` to `Tree Borrows`

Rust's optimizer relies on LLVM `noalias` metadata derived from Rust's aliasing model; violating it in `unsafe` Rust or FFI code causes silent miscompilation (Undefined Behavior). **Tree Borrows** (Villani et al., 2025) succeeds **Stacked Borrows** (Jung et al., 2019) as Rust's next-generation aliasing specification implemented in **Miri** (`-Zmiri-tree-borrows`) ([BorrowSanitizer, Dec 11, 2026](https://arxiv.org/html/2612.19480v1); [Undefined Behavior Across Foreign Function Boundaries, ICSE 2025](https://www.computer.org/csdl/proceedings-article/icse/2025/056900a704/251mGWkQmIw)):

- **Tree-Structured Per-Byte Permissions**: Every allocation owns a tree of borrow tags (root = `Unique`). Deriving a reference creates a child tag: shared `&T` starts `Frozen` (read-only), while `&mut T` / `Box<T>` starts **`Reserved`** and only transitions to `Unique` upon its **first write** (lazy activation). Permissions decrease monotonically toward `Disabled` on conflicting foreign accesses ([BorrowSanitizer](https://arxiv.org/html/2612.19480v1)).
- **Protectors on Function Entry**: Reference arguments undergo a function-entry retag and become **protected** until the function returns; any foreign write that transitions a protected tag to `Disabled` is immediate UB—even if the reference is never dereferenced again—preserving LLVM `noalias` assumptions across calls ([BorrowSanitizer](https://arxiv.org/html/2612.19480v1)).
- **Key Relaxations vs. Stacked Borrows**: Tree Borrows permits offsetting a pointer derived from a sub-borrow to access sibling bytes within the same allocation, and delays asserting permission validity until first use—making it significantly more permissive for real-world `unsafe` and FFI patterns (though still stricter than Stacked Borrows on certain `Reserved` aliasing edge cases) ([ICSE 2025 FFI UB Study](https://www.computer.org/csdl/proceedings-article/icse/2025/056900a704/251mGWkQmIw)).

## 2. The FFI Verification Gap: `Miri` -> `MiriLLI` (2025) -> `BorrowSanitizer` (Dec 2026)

- **Miri's FFI Blind Spot**: While `Miri` can invoke compiled native shared libraries via `libffi`, it restricts supported argument types and **cannot detect UB occurring inside foreign C/C++/Zig code** ([ICSE 2025 FFI UB Study](https://www.computer.org/csdl/proceedings-article/icse/2025/056900a704/251mGWkQmIw)).
- **`MiriLLI` (ICSE 2025)**: Researchers coupled Miri with LLVM's `LLI` interpreter to jointly execute Rust + foreign LLVM IR across `9,130` real-world crates.io test cases, uncovering Tree Borrows UB violations in **3 popular crates with `> 10,000` average daily downloads**—and noting that Miri's Tree Borrows currently treats wildcard (int-to-ptr) tags permissively unless **strict provenance** is explicitly enabled ([arXiv:2404.11671](https://arxiv.org/pdf/2404.11671)).
- **`BorrowSanitizer` (`BSan`, December 11, 2026)**: A major late-2026 research breakthrough introducing a **compiled native sanitizer** implementing Tree Borrows directly across Rust and C/C++ FFI boundaries (e.g., catching a C++ root allocation written while a Rust `Frozen` child handle is protected)—overcoming Miri's interpreter slowdown and FFI blindness ([BorrowSanitizer, Dec 11, 2026](https://arxiv.org/html/2612.19480v1)).

## 3. Design Trade-Offs & Failure Modes

- **Interpreter Speed vs. Coverage**: `cargo +nightly miri test -Zmiri-tree-borrows -Zmiri-strict-provenance` is indispensable for pure-Rust `unsafe` unit tests (allocators, lock-free queues, FFI struct marshaling) but runs `10x`–`100x` slower than native and cannot run full GPU/network/OS-syscall integration tests.
- **Uninit & `MaybeUninit<T>` Traps at FFI**: C/C++ tolerate indeterminate bytes in `unsigned char`/`std::byte`, whereas calling `MaybeUninit::assume_init()` in Rust on partially initialized FFI out-params is immediate UB ([ICSE 2025 FFI UB Study](https://www.computer.org/csdl/proceedings-article/icse/2025/056900a704/251mGWkQmIw)).
- **Research Maturity of `BSan`**: `BorrowSanitizer` (Dec 2026) is an arXiv research sanitizer rather than an upstream `rustc -Zsanitizer=...` flag yet; teams should gate CI on Miri (`-Zmiri-tree-borrows`) + ASan/UBSan today while tracking `BSan` upstreaming.

## 4. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: Tree Borrows state machine (`Reserved`, `Unique`, `Frozen`, `Disabled`, function-entry protectors), Miri `libffi` foreign-UB limitation, `MiriLLI` ICSE 2025 evaluation (`9,130` test cases; 3 crates >10k daily downloads with Tree Borrows violations), and `BorrowSanitizer` (`arXiv:2612.19480v1`, Dec 11, 2026).
- **Speculation / Open Questions**: Timeline for Tree Borrows becoming Miri's default and for `BorrowSanitizer` to land in upstream `rustc`/LLVM nightly sanitizers.

## 5. Relevance to `developing-today/code` (Rust / Zig / Roc FFI)

- **Immediate CI Safety Gate**: Any `unsafe` Rust crate in `developing-today/code`—especially `Roc Arcade` host ABI shims, `Diplomat`/`UniFFI` bridges, `libghostty-vt` C bindings, and custom allocators—should run nightly `cargo miri test -Zmiri-tree-borrows -Zmiri-strict-provenance` on its pure-Rust marshaling logic, paired with ASan/UBSan on C/Zig FFI integration tests.
- **Next Step**: Define our workspace Miri (`-Zmiri-tree-borrows`) + FFI sanitizer CI matrix in [miri-tree-borrows-and-borrowsanitizer-ci-gate-for-rust-zig-ffi.md](./miri-tree-borrows-and-borrowsanitizer-ci-gate-for-rust-zig-ffi.md).
