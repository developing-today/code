# Rust Compiler Unstable Flag: `-Z emit-thin-lto`

- **Track / Cells**: Track I (`I787-I789`)
- **Batch**: `21513-b595` (`code-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [The Rust Unstable Book -- emit-thin-lto](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/emit-thin-lto.html)

## 1. Purpose and Default Behavior

`-Z emit-thin-lto=<bool>` (default: `yes` / `true`) is an unstable `rustc` codegen flag that controls whether LLVM ThinLTO summary indexes are emitted alongside LLVM bitcode inside compiled `.rlib` object files when bitcode emission is active.

By default, when `rustc` compiles a library crate with `-C embed-bitcode=yes` (the default for crates that may participate in downstream LTO), LLVM writes ThinLTO module summary data into the embedded bitcode sections. These summaries allow a downstream binary or cdylib crate compiled with `-C lto=thin` (or Cargo's default local ThinLTO across codegen units) to perform fast, parallel cross-module inlining and dead-code elimination without deserializing full IR for every upstream module.

## 2. Semantics of `-Z emit-thin-lto=no`

Passing `-Z emit-thin-lto=no` suppresses ThinLTO summary generation in emitted LLVM bitcode:

- **Impact on `.rlib` artifacts**: Slightly reduces `.rlib` compile time and disk footprint when ThinLTO summaries are unneeded, while still preserving full bitcode if `-C embed-bitcode=yes` remains set.
- **Impact on downstream LTO**: Downstream crates attempting `-C lto=thin` cannot use ThinLTO summary-guided importing on modules built without ThinLTO summaries (forcing fallback to non-ThinLTO / fat-LTO or skipping ThinLTO import depending on linker/LTO mode).
- **Interaction with `-C embed-bitcode=no`**: When `-C embed-bitcode=no` is already enabled (for example, Cargo automatically passes `-C embed-bitcode=no` for dependency crates when the build profile disables LTO), no bitcode is embedded at all, making `-Z emit-thin-lto=no` redundant.

## 3. Interaction with LTO and Codegen-Unit Pipelines

| Flag Combination                                   | Bitcode in `.rlib` | ThinLTO Summaries | Typical Use Case                                                         |
| :------------------------------------------------- | :----------------- | :---------------- | :----------------------------------------------------------------------- |
| Default (`embed-bitcode=yes`, `emit-thin-lto=yes`) | Present            | Present           | Standard distributable `.rlib` supporting both thin and fat LTO          |
| `embed-bitcode=yes`, `-Z emit-thin-lto=no`         | Present            | Omitted           | Diagnostic isolation of ThinLTO summary bugs or fat-LTO-only experiments |
| `-C embed-bitcode=no`                              | Omitted            | Omitted           | Fast dev/CI builds where downstream LTO is disabled                      |

## 4. Engineering Relevance for Rust Toolchains and CI

- **Diagnosing LLVM ThinLTO regressions**: Toggling `-Z emit-thin-lto=no` isolates whether a codegen ICE, linker failure, or unexpected binary size regression stems from LLVM ThinLTO summary indexing versus core LLVM IR optimization.
- **Build-cache size awareness**: In large Rust workspaces with remote binary caches (such as Nix or sccache), understanding how `-C embed-bitcode` and `-Z emit-thin-lto` govern `.rlib` size helps keep cache footprints lean when LTO is not requested.

## 5. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary Rust Unstable Book URL resolves (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/emit-thin-lto.html`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.
