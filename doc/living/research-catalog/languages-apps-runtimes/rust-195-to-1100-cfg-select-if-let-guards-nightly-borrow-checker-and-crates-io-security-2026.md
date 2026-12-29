# Rust 1.95 to 1.100.1 (Apr–Nov 2026): cfg_select!, if-let Match Guards, Nightly Next-Gen Borrow Checker & crates.io Security

- **Slug**: `rust-195-to-1100-cfg-select-if-let-guards-nightly-borrow-checker-and-crates-io-security-2026`
- **Category**: Rust Language Evolution, Compiler Ergonomics & Supply-Chain Security
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Rust 1.95 cfg_select!, Nightly Borrow Checker & Supply-Chain Hygiene for id Starter](./rust-195-cfg-select-polonius-nightly-and-supply-chain-hygiene-for-id-starter.md)
  - [Rust 1.95 to 1.100.1 (2026 Refresh): Never Type, Cargo Publish Age, C-Variadics & Parallel Frontend](./rust-195-to-1100-1-2026-refresh-never-type-cargo-publish-age-c-variadics-algebraic-fp-and-parallel-frontend-2026.md)
  - [Rust 1.100.1 Cargo Publish Age, Unused Deps & C-Variadics for id & Fleet Starter](./starter-rust-1100-1-cargo-publish-age-unused-deps-and-c-variadics-for-id-and-fleet-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Across **April–November 2026**, Rust maintained a crisp six-week stable cadence from **`1.95.0`** (April 16, 2026) through **`1.96.1`** (June 30), **`1.97.0`/`1.97.1`** (July 9/16), **`1.98.0`/`1.98.1`** (September 3), and **`1.100.1`** (November 27, 2026) ([Rust Release Announcements](https://blog.rust-lang.org/releases/), [The Rust Blog](https://blog.rust-lang.org/)). On the language ergonomics side, **`1.95.0`** stabilized **`cfg_select!`** (superseding the ubiquitous `cfg-if` crate in `std`) and **`if let` guards in `match` arms** (building on `1.88`'s `let` chains), while nightly enabled the **next iteration of the borrow checker** in July 2026 ([Announcing Rust 1.95.0](https://blog.rust-lang.org/2026/04/16/Rust-1.95.0/), [The Rust Blog](https://blog.rust-lang.org/)). On the ecosystem security front, 2026 brought both an updated **crates.io malicious crate notification policy** (February 2026) and a formal **September 2026 security alert warning of targeted attacks on prominent Rustaceans**.

## 2. 2026 Language, Compiler & Security Milestones

| Milestone                                           | Date & Details                                                                                                                                                                                                                                                   | Concrete Engineering Impact                                                                               |
| --------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| **`cfg_select!` (`1.95.0`)**                        | Stabilized compile-time `match`-style `cfg` macro expanding the first true arm; replaces `cfg-if` with slightly different syntax ([Rust 1.95.0](https://blog.rust-lang.org/2026/04/16/Rust-1.95.0/))                                                             | Eliminates `cfg-if` dependency churn across cross-platform Linux/macOS/Android/Wasm crates                |
| **`if let` Match Guards & `const` APIs (`1.95.0`)** | `match` arms accept `if let Pat = expr` guards (not counted toward exhaustiveness, like `if` guards); stabilized `const` `fmt::from_fn`, `ControlFlow::is_break`, `ControlFlow::is_continue` ([Rust 1.95.0](https://blog.rust-lang.org/2026/04/16/Rust-1.95.0/)) | Cleaner parser, protocol-dispatch, and FFI error-handling arms without nested `match` blocks              |
| **Next-Gen Borrow Checker on Nightly**              | Enabled on nightly (July 2026) alongside the **2026 Rust Debugging Survey** results (Sep 7, 2026) ([The Rust Blog](https://blog.rust-lang.org/))                                                                                                                 | Lets teams test Polonius-era NLL edge cases early in CI before stabilization                              |
| **Supply-Chain & Maintainer Security**              | Updated **crates.io malicious crate notification policy** (Feb 13, 2026) + formal **targeted-attack advisory** against prominent Rust maintainers (Sep 2026) ([The Rust Blog](https://blog.rust-lang.org/))                                                      | Reinforces pinning lockfiles, enforcing Cargo publish-age cooldowns, and auditing transitive crates in CI |

## 3. Trade-Offs & Failure Modes

- **`if let` Guard Exhaustiveness Caveat**: Just like ordinary `if` guards, `rustc` does not factor `if let` match guards into exhaustiveness checking—so matches using them still require a fallback arm (which can mask missing enum variants if used overzealously) ([Rust 1.95.0](https://blog.rust-lang.org/2026/04/16/Rust-1.95.0/)).
- **Targeted Maintainer Phishing / Account Takeover**: The September 2026 Rust Blog alert highlights that even memory-safe Rust workspaces face real-world credential/social-engineering risks via compromised upstream crates—making `cargo-deny`, publish-age cooldowns, and minimal dependency graphs (`cfg_select!` over `cfg-if`) practical security controls.

## 4. Concrete Relevance to `developing-today/code` (`id`, `fleet`, `super`, `launchpad`)

- **Trim `cfg-if` Across Workspaces**: Now that our toolchain floor exceeds `1.95.0`, migrate platform-dispatch macros (`wasm32` / `android` / `linux` / `macos`) to built-in `cfg_select!` to shave transitive dependencies.
- **Pair `1.100.1` Security Hygiene with Nightly Borrow-Checker Checks**: Enforce Cargo publish-age / `cargo-deny` rules in CI in response to the 2026 crates.io threat landscape, and optionally test tricky self-referential/parser code against the nightly next-gen borrow checker.

## 5. Verification & Epistemic Notes

- **Verified Facts**: Rust `1.95.0` (Apr 16, 2026: `cfg_select!`, `if let` match guards with exhaustiveness caveat, `const` `fmt::from_fn` / `ControlFlow::is_break` / `ControlFlow::is_continue`), release timeline (`1.96.1` Jun 30, `1.97.0` Jul 9, `1.97.1` Jul 16, `1.98.0`/`1.98.1` Sep 3, `1.100.1` Nov 27, 2026), next-iteration borrow checker on nightly (Jul 2026), 2026 Rust Debugging Survey (Sep 7, 2026), crates.io malicious crate notification policy (Feb 13, 2026), and targeted attacks alert (Sep 2026) are verified directly from `blog.rust-lang.org`.
