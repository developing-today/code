# Track I Supplement (I70-I72): Fast Unix ELF Linkers (mold & LLVM lld) for Rust Cargo Workflows

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Build Systems, Cargo, Toolchains, Packaging & CI Engineering) -- `I70`, `I71`, `I72`
- **Created**: 2026-12-12T10:00:00Z

## 1. Scope & Motivation

In large Rust workspaces with many integration test binaries and debug symbols,
incremental `rustc` codegen often completes in under a second while the default
GNU `ld` linker spends several seconds merging object files. Switching the Unix
ELF linker to `mold` or LLVM `lld` eliminates the link-stage bottleneck on
rapid edit-compile-test cycles without altering Rust semantics.

## 2. Linker Comparison & Cargo Configuration (`I70`)

| Linker / Method        | Characteristics                                                                                                                                                                                                                                             | Typical Invocation                               |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------ |
| **GNU `ld` (default)** | Ubiquitous, single-threaded bottleneck on large debug ELF binaries                                                                                                                                                                                          | Implicit system default                          |
| **LLVM `lld`**         | Mature, widely packaged across Linux distros and Rust toolchains                                                                                                                                                                                            | `rustflags = ["-C", "link-arg=-fuse-ld=lld"]`    |
| **`mold`**             | High-concurrency drop-in Unix ELF linker by the original author of LLVM `lld`; in August 2026 benchmarks, links 4.9x faster than `lld` and 1.9x faster than `wild` at the median across large C/C++/Rust binaries; supports x86-64, ARM 32/64, RISC-V 32/64 | `rustflags = ["-C", "link-arg=-fuse-ld=mold"]`   |
| **`mold -run`**        | Intercepts linker invocation when gcc's `-fuse-ld=` does not accept a custom path or older gcc lacks `mold` support                                                                                                                                         | `mold -run cargo build` / `mold -run cargo test` |

Example `.cargo/config.toml` target configuration:

```toml
[target.x86_64-unknown-linux-gnu]
linker = "clang"
rustflags = ["-C", "link-arg=-fuse-ld=mold"]
```

Primary references:

- `mold` Official Repository & Benchmarks (`rui314/mold`): https://github.com/rui314/mold

## 3. Adoption Pitfalls & CI Hygiene (`I71`)

- **Do Not Break Contributors Without `mold` Installed**: Hardcoding
  `-fuse-ld=mold` in a committed repo `.cargo/config.toml` causes build
  failures on developer machines or minimal containers that lack `mold`. Prefer
  user-level `~/.cargo/config.toml`, `CARGO_TARGET_<TRIPLE>_RUSTFLAGS`, or
  documented dev-shell environments (e.g., Nix flake / devcontainer) that
  provision the linker.
- **Rustflags Override Precedence**: Setting `RUSTFLAGS` in the environment
  silently overrides `target.<triple>.rustflags` from `.cargo/config.toml`;
  prefer `CARGO_ENCODED_RUSTFLAGS` or target-scoped env vars in CI scripts.
- **Where Fast Linkers Help Most**: Debug builds and test suites with dozens of
  executables see the largest wall-clock drop; release builds with ThinLTO/FatLTO
  spend most of their time in LLVM optimization passes rather than final ELF
  linking.

## 4. Toolchain Guidelines for ID (`I72`)

1. **Provision `mold` (with `lld` Fallback) in Linux Dev Shells and CI Runners**:
   Ensure the linker binary and driver (`clang` or modern `gcc`) are pinned in
   the development environment before referencing `-fuse-ld=mold`.
2. **Keep Personal Linker Flags Out of Committed `.cargo/config.toml` Unless
   Guaranteed by the Build Environment**: Avoid forcing local build failures on
   unconfigured hosts; document `mold -run cargo test` as a zero-config option.
3. **Measure Incremental Test-Loop Latency Before & After**: Track link time
   via `cargo build --timings` to verify that link duration actually dominates
   the target crate's rebuild cycle.
   | Linker / Method | Characteristics | Typical Invocation |
   | --- | --- | --- |
   | **GNU `ld` (default)** | Ubiquitous, single-threaded bottleneck on large debug ELF binaries | Implicit system default |
   | **LLVM `lld`** | Mature, widely packaged across Linux distros and Rust toolchains | `rustflags = ["-C", "link-arg=-fuse-ld=lld"]` |
   | **`mold`** | High-concurrency drop-in Unix ELF linker by the original author of LLVM `lld`; in August 2026 benchmarks, links 4.9x faster than `lld` and 1.9x faster than `wild` at the median across large C/C++/Rust binaries; supports x86-64, ARM 32/64, RISC-V 32/64 | `rustflags = ["-C", "link-arg=-fuse-ld=mold"]` |
   | **`mold -run`** | Intercepts linker invocation when gcc's `-fuse-ld=` does not accept a custom path or older gcc lacks `mold` support | `mold -run cargo build` / `mold -run cargo test` |
