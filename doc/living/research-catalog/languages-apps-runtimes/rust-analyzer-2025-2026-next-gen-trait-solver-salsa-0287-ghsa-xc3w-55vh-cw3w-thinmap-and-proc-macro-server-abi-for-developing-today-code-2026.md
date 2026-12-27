# `rust-analyzer` & `salsa` `0.28.7` (2025–2026): Next-Gen Trait Solver Replacing Chalk, `GHSA-xc3w-55vh-cw3w` UAF Hardening, `ThinMap` Memory Cuts, and `proc-macro-srv` ABI Isolation for `developing-today/code`

- **Category:** Languages, Apps & Runtimes (`Research Library Lane 3`)
- **Status:** Deep-dive reference (verified December 2026)
- **Tracking:** `Refs #20785`
- **Target Systems:** `developing-today/code` monorepo DX (Nix devshells, Rust + Android/musl targets), `id` & `Fleet` compiler/incremental-query architecture, `Roc` & `ZLS` language-server parity
- **Related Catalog Entries:**
  - [Rust Polonius Alpha and Next-Gen Trait Solver (2026): Project Goals, Pin Ergonomics, and Formality](./rust-polonius-alpha-and-next-gen-trait-solver-2026-project-goals-pin-ergonomics-and-formality-2026.md)
  - [Rust `1.101` (Dec 2026) Release Audit: Stabilizations, ABI, Cargo, and Migration for `id`, `Fleet`, and `Roc`](./rust-1101-dec-2026-release-audit-stabilizations-abi-cargo-and-migration-for-id-fleet-and-roc-2026.md)
  - [ZLS (Zig Language Server) `0.15`–`0.17.1`: Workspace Symbols, Build-on-Save, Per-Module Imports, and Build System Protocol](./zls-zig-language-server-015-to-0171-workspace-symbols-build-on-save-per-module-imports-and-build-system-protocol-2026.md)
  - [`stabby` `72.1.16` and Rust ABI-Stable Plugin Boundaries (2025–2026)](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md)
  - [`sccache` `0.20`–`0.22` (Dec 2026): Rust Proc-Macro Caching, ThinLTO, Git Worktrees, and Cloudflare R2 Nix Builds](./sccache-020-to-022-dec-2026-rust-proc-macro-caching-thinlto-git-worktrees-and-cloudflare-r2-nix-builds-2026.md)
  - [`rustc` 2026 Compiler Speedups: 64-Byte AST Nodes, `rustc_codegen_gcc` Cross-LTO, and Cranelift Backends](./rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026.md)

## 1. Executive Summary

Between August 2025 and December 2026, **`rust-analyzer`** (through **Changelog `#358`**, Dec 14, 2026) and its underlying incremental query engine **`salsa`** (`0.28.3`–`0.28.7`, Nov 28, 2026) underwent three structural transformations that directly affect large Rust monorepos, Nix devshells, and incremental compiler/LSP design:

1. **Chalk retired in favor of `rustc`'s shared next-generation trait solver:** Starting in August 2025 (`rust-analyzer#20443`), `rust-analyzer` replaced Chalk trait solving with the shared `rustc` next-gen solver—improving autocomplete latency on blanket-trait-heavy workspaces (such as Bevy) and unblocking instant as-you-type type diagnostics instead of waiting for `cargo check` ([rust-analyzer#20443](https://github.com/rust-lang/rust-analyzer/issues/20443); [Rust Project Goals 2026](https://goals.rust-lang.org/2026/next-solver.html)).
2. **Sustained 2026 memory & algorithmic hardening:** Token-tree compaction (`-32 MB` on self-build in `v0.3.3025`), **`ThinMap`** backed by `ThinVec` (`-38 MB` on self-build in `v0.3.3105`), fixing an accidentally quadratic type-inference path (`v0.3.3130`), and `1 CGU` release builds (`v0.3.2921`) trimmed RSS across multi-crate workspaces ([Changelog #330](https://rust-analyzer.github.io/thisweek/2026/06/01/changelog-330.html); [daily.dev rust-analyzer feed](https://daily.dev/sources/rustanalyzer)).
3. **`salsa` `0.28.5` security floor (`GHSA-xc3w-55vh-cw3w`) & `0.28.7` SIEVE eviction:** On **September 24, 2026**, `salsa 0.28.5` patched a **use-after-free vulnerability** in interned values and cached function results (`GHSA-xc3w-55vh-cw3w`), followed in `0.28.6`–`0.28.7` (Nov 2026) by removing memo lifetime transmutes, sharding tracked-query synchronization, and adding opt-in **SIEVE cache eviction** padded against false sharing ([salsa CHANGELOG](https://github.com/salsa-rs/salsa/blob/master/CHANGELOG.md)).

## 2. Next-Generation Trait Solver Migration (Replacing Chalk)

For years, `rust-analyzer` relied on **Chalk** while `rustc` evolved its own trait solver, causing semantic drift on complex blanket impls, GATs, and newer Rust features. In August 2025, the `rust-analyzer` team temporarily paused stable weekly releases to cut over to `rustc`'s shared **next-generation trait solver** ([rust-analyzer#20443](https://github.com/rust-lang/rust-analyzer/issues/20443); [r/rust discussion](https://www.reddit.com/r/rust/comments/1mtfwjf/rustanalyzer_weekly_releases_paused_in/)).

- **Unified semantics:** `rust-analyzer` stopped solving traits with Chalk entirely, aligning IDE method resolution and trait coherence with `rustc`'s 2026 project goal ([Rust Project Goals 2026](https://goals.rust-lang.org/2026/next-solver.html)).
- **As-you-type feedback:** Because the solver now matches `rustc` more faithfully, `rust-analyzer` can progressively promote native type-mismatch diagnostics out of experimental status—giving immediate red squiggles without waiting for a save-triggered `cargo check` pass.
- **Residual caveat:** Trait-heavy workspaces still hit occasional edge-case panics during re-entry (e.g., trait solver re-entry panic fixed in Changelog `#346`) and quadratic inference traps (fixed in Changelog `#355`, `v0.3.3130`).

## 3. 2026 Memory, Performance & Supply-Chain Milestones

| Release / Changelog                             | Date (2026)     | Key Engineering Changes                                                                                                                                                                                                                                                               | Impact on `developing-today/code`                                                                                  |
| :---------------------------------------------- | :-------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------------- |
| **`v0.3.2921` (`#330`)**                        | Jun 1, 2026     | Always use sysroot crates for `proc-macro-srv` (`#22500`); decouple `proc-macro-srv` CI from `salsa` (`#22501`); release builds use `1 CGU` (`#22492`, `#22502`) ([Changelog #330](https://rust-analyzer.github.io/thisweek/2026/06/01/changelog-330.html)).                          | Cleaner sysroot coupling for Nix/custom toolchains and better release-binary codegen.                              |
| **`v0.3.3025` (`#342`)**                        | Aug 24, 2026    | Optimized token-tree storage, saving **32 MB** on `rust-analyzer`'s self-build ([daily.dev](https://daily.dev/sources/rustanalyzer)).                                                                                                                                                 | Reduces baseline RSS in macro-heavy crates (`tokio`, `serde`, `uniffi`).                                           |
| **`#349` / `v0.3.3089` (`#350`)**               | Oct 2026        | Switched library/autopublish crates to **trusted publishing**; synced target-feature implications from `rustc_target`; added function inlining into macro calls (`#23428`) ([Changelog #350](https://rust-analyzer.github.io/thisweek/2026/10/19/changelog-350.html)).                | Hardens crates.io release provenance and improves refactoring inside macro invocations.                            |
| **`v0.3.3105` (`#352`)**                        | Nov 2026        | Introduced **`ThinMap`** (backed by `ThinVec` for small maps, disallowing ZSTs in `#354`), saving **38 MB** on `self` ([daily.dev](https://daily.dev/sources/rustanalyzer)).                                                                                                          | Cuts heap fragmentation across thousands of small symbol/scope maps.                                               |
| **`v0.3.3121` (`#354`) & `v0.3.3130` (`#355`)** | Nov 16–23, 2026 | Improved `#[cfg(target)]` completions for **macOS, iOS, Android, and musl**; added `--num-threads` to `lsif`; fixed an accidentally quadratic type-inference bug; weekly cadence sustained through **`#358` (Dec 14, 2026)** ([This Week](https://rust-analyzer.github.io/thisweek)). | Directly improves cross-platform `cfg` editing for `id` (Android/musl/macOS) and large-workspace indexing latency. |

## 4. `salsa` `0.28.3`–`0.28.7`: Security Floor (`GHSA-xc3w-55vh-cw3w`) & SIEVE Eviction

Because `salsa` powers both `rust-analyzer` and emerging Rust compilers/incremental tools, its late-2026 changelog carries two critical takeaways ([salsa CHANGELOG](https://github.com/salsa-rs/salsa/blob/master/CHANGELOG.md)):

- **Mandatory security floor (`>= 0.28.5`, Sep 24, 2026):** `salsa 0.28.5` remediated **`GHSA-xc3w-55vh-cw3w`**, a **use-after-free vulnerability** in interned values and cached function results (`#1329`, `#1328`) that could leak process memory or enable arbitrary code execution on attacker-controlled inputs. Any `developing-today/code` tool or LSP embedding `salsa` must enforce `>= 0.28.5` (and ideally `>= 0.28.7`).
- **Cache-line & eviction engineering (`0.28.6`–`0.28.7`, Nov 22–28, 2026):**
  - Eliminated quadratic lookups on tracked structs with identical identity fields (`#1423`) and removed unsafe memo lifetime transmutes (`#1378`).
  - Added opt-in **SIEVE eviction** (`salsa_unstable`, `#1226`, `#1438`) to bound long-running daemon memory.
  - Padded SIEVE admission state to prevent **false sharing** (`#1455`) and moved the dependency-graph lock off the current revision's cache line (`#1447`), while including memo tables in memory reports (`#1454`).

## 5. `rust-analyzer-proc-macro-server` & Unstable DLL/ABI Isolation

Because `rustc` intentionally keeps its procedural-macro ABI unstable across compiler versions, `rust-analyzer` cannot safely `dlopen` arbitrary proc-macro `.so`/`.dll` artifacts directly into its own address space across toolchains. Instead, each `rustc` sysroot ships a toolchain-matched **`rust-analyzer-proc-macro-server`** binary that `rust-analyzer` spawns and drives over a **versioned JSON IPC protocol** ([Rust Users Forum, Jun 2025](https://users.rust-lang.org/t/rust-analyzer-in-vscode-cannot-create-expander-for-macros-error-unsupported-metadata-version-10/130964/4)).

- **Operational failure mode (Nix / `rustup` drift):** Switching active Rust toolchains (e.g., entering a different Nix flake devshell or updating `rust-toolchain.toml`) without restarting `rust-analyzer` leaves a stale `proc-macro-server` running, producing `Cannot create expander ... Unsupported metadata version` errors. Always pair `rust-analyzer` and `rust-analyzer-proc-macro-server` from the exact same Nix/rustup sysroot.
- **Architectural lesson for `developing-today/code`:** When crossing unstable Rust ABI boundaries (such as `Roc` host plugins or `id` extensions) without paying the complexity of `stabby` or C-ABI marshaling, an **out-of-process, sysroot-matched worker speaking a versioned IPC protocol** cleanly decouples host upgrades from plugin ABI churn.

## 6. Concrete Relevance to `developing-today/code`

1. **Pin Nix devshell `rust-analyzer` + `rustc` sysroot together:** Ensure every Nix devshell exports `rust-analyzer` and `rustc`/`rust-analyzer-proc-macro-server` from the same toolchain derivation so `Unsupported metadata version` proc-macro failures never surface during branch switches.
2. **Audit `salsa` >= `0.28.5` (prefer `0.28.7`):** Add `GHSA-xc3w-55vh-cw3w` to `cargo-deny` / dependency hygiene checks for any internal compiler, LSP, or incremental-query crate that adopts `salsa`.
3. **Adopt `ThinMap` & SIEVE cache-line hygiene patterns:** `rust-analyzer`'s `ThinMap` (`-38 MB` via `ThinVec` small-map storage) and `salsa 0.28.7`'s cache-line padding against false sharing offer directly transferable Rust performance patterns for `id` and `Fleet` in-memory indexes.

## 7. Primary Sources

- [This Week In `rust-analyzer` (Changelogs `#355`–`#358`, through Dec 14, 2026)](https://rust-analyzer.github.io/thisweek)
- [`rust-analyzer` Changelog `#330` (`v0.3.2921`, Jun 1, 2026 — sysroot `proc-macro-srv` & `1 CGU`)](https://rust-analyzer.github.io/thisweek/2026/06/01/changelog-330.html)
- [`rust-analyzer` Changelog `#350` (`v0.3.3089`, Oct 19, 2026)](https://rust-analyzer.github.io/thisweek/2026/10/19/changelog-350.html)
- [GitHub — `rust-lang/rust-analyzer#20443`: New Trait Solver Migration Issues (Aug 12, 2025)](https://github.com/rust-lang/rust-analyzer/issues/20443)
- [Rust Project Goals 2026 — Stabilize the Next-Generation Trait Solver](https://goals.rust-lang.org/2026/next-solver.html)
- [GitHub — `salsa-rs/salsa` `CHANGELOG.md` (`0.28.3`–`0.28.7`, `GHSA-xc3w-55vh-cw3w`, SIEVE eviction)](https://github.com/salsa-rs/salsa/blob/master/CHANGELOG.md)
- [daily.dev — `rust-analyzer` Weekly Changelogs `#342`–`#355` (`ThinMap`, token-tree memory savings, `#[cfg(target)]` Android/musl)](https://daily.dev/sources/rustanalyzer)
- [Rust Users Forum — `rust-analyzer-proc-macro-server` Versioned JSON IPC & Metadata Version Mismatch (Jun 2025)](https://users.rust-lang.org/t/rust-analyzer-in-vscode-cannot-create-expander-for-macros-error-unsupported-metadata-version-10/130964/4)
- [Reddit `r/rust` — `rust-analyzer` Weekly Releases Paused for Next Trait Solver (Aug 18, 2025)](https://www.reddit.com/r/rust/comments/1mtfwjf/rustanalyzer_weekly_releases_paused_in/)
