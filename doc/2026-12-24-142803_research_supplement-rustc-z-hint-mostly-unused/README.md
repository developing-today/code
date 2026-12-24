# Research Supplement: `rustc -Z hint-mostly-unused` Unstable Flag

- Batch: `21513-b646` (`offset-producer-seat`)
- Track / Cells: Track I (`I853-I855`)
- References: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: https://doc.rust-lang.org/beta/unstable-book/compiler-flags/hint-mostly-unused.html

## Overview

The unstable compiler flag `-Z hint-mostly-unused` hints to `rustc` that most
items in the crate being compiled will likely remain unused by downstream
crates. It is an advisory compilation-speed optimization hint and does not
guarantee specific codegen behavior.

## Core Semantics

1. **Deferred Code Generation**: `rustc` defers as much code generation as
   possible for functions in the hinted crate until downstream crates actually
   invoke them, reusing the same MIR/metadata mechanisms as cross-crate
   inlining. Functions that are never invoked never undergo code generation.
2. **Performance Trade-Off**: Can substantially reduce compile times for large
   library dependencies where callers invoke only a small subset of thousands
   of exported functions; conversely, it may slow down compilation when a large
   share of the crate is actually used or invoked across many downstream
   crates.
3. **Exclusions**: Does not defer codegen for `extern` functions or functions
   annotated with `#[inline(never)]`.
4. **Per-Dependency Cargo Configuration**: On nightly Cargo, can be scoped to
   a single dependency via `cargo-features = ["profile-rustflags"]` and
   `[profile.release.package.<dep>] rustflags = ["-Zhint-mostly-unused"]`.

## Implementation Notes for Build & Toolchain Specs

- Apply `-Z hint-mostly-unused` selectively to wide API-surface dependencies
  (such as generated SDK or binding crates) rather than workspace-wide.
- Measure both dependency build time and downstream crate codegen time before
  adopting, since deferred monomorphization shifts work into callers.
