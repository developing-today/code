# Rust Compiler `-Z dual-proc-macros` Research Supplement

- Story: `developing-today/code#21513` (Track I, cells `I784-I786`; parent `#18437`, epic `#20785`)
- Primary Source: The Rust Unstable Book, `dual-proc-macros` (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/dual-proc-macros.html`)

## 1. Problem Context

In normal Rust cross-compilation (e.g., `host = x86_64-unknown-linux-gnu`, `target = aarch64-unknown-linux-gnu`), procedural macro crates (`crate-type = ["proc-macro"]`) are compiled **only for the host** because `rustc` loads them as dynamic libraries (`.so`/`.dylib`/`.dll`) into the host compiler process during macro expansion.

However, several advanced build workflows need a proc-macro crate's artifacts to exist for **both** the host and the target:

1. **Cross-Compiling `rustc` / `rustdoc` / Compiler Plugins**: When building a Rust toolchain or `rust-analyzer` / custom driver that will _run on the target_ and itself expand macros.
2. **Hermetic Multi-Target Build Systems (Bazel / Buck2 / Nix)**: When a single crate graph builds target-side metadata or tests alongside host-side macro expansion and needs `rustc` to accept both host and target proc-macro dependencies simultaneously.
3. **Unit-Testing Proc-Macro Internals on Target**: Ensuring target-compiled crates can inspect or link metadata consistently when `rustc` resolves `--extern` proc-macro crates.

## 2. Mechanism

Passing `-Z dual-proc-macros` to nightly `rustc` instructs the compiler's crate loader (`rustc_metadata`) to allow and resolve procedural macro crates built for **both** the host architecture (used for actual macro expansion inside `rustc`) and the target architecture (used for target-side metadata/type-checking or downstream target linking).

Invocation pattern:

```bash
rustc +nightly -Z dual-proc-macros --target aarch64-unknown-linux-gnu ...
```

Key behavioral invariants:

- **Host Dylib Still Executes Expansion**: Even with `-Z dual-proc-macros`, `rustc` never attempts to execute target-architecture machine code on the host; it strictly loads the host-compiled proc-macro dylib for expansion while using the target-compiled crate where target metadata is required.
- **Strict Crate Consistency**: Both the host and target builds of a proc-macro crate must come from the same crate source/SVH (strict version hash) so macro definitions and exported item IDs match cleanly.
- **Not Needed for Standard Cargo Cross-Builds**: Regular application cross-compilation via `cargo build --target <triple>` already schedules host-only proc-macro builds automatically without `-Z dual-proc-macros`.

## 3. Relevance to `developing-today/code`

In `developing-today/code` Nix/cross-compilation pipelines (e.g., building `aarch64` or `x86_64` binaries and custom Rust tooling), knowing the exact boundary between standard host-only proc-macro resolution and `-Z dual-proc-macros` avoids misdiagnosing cross-target `proc-macro` metadata errors.
