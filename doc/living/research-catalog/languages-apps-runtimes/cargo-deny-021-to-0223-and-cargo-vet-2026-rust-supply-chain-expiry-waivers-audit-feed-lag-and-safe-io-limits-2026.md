# `cargo-deny` (`0.21.0`–`0.22.3`) & `cargo-vet` (2025–2026): Rust Supply-Chain Expiry Waivers, Edge-Capped Ignores, Audit-Feed Lag & Safe-I/O Auditing Limits

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b045`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [EmbarkStudios/cargo-deny `CHANGELOG.md` (`0.21.0`–`0.22.3`, Nov–Dec 2026)](https://github.com/EmbarkStudios/cargo-deny/blob/main/CHANGELOG.md)
  - [Light Squares — A Look at `cargo-vet` in 2026 (Aug 12, 2026)](https://www.lightsquares.dev/blog/cargo-vet-in-2026)
  - [Auditing Rust Crates Effectively (`arXiv:2602.06466v1`, Feb 6, 2026)](https://arxiv.org/html/2602.06466v1)
  - [Cargo Sherlock: An SMT-Based Checker for Software Trust Costs (Dec 2025)](https://www.researchgate.net/publication/398720056_Cargo_Sherlock_An_SMT-Based_Checker_for_Software_Trust_Costs)

## Executive Summary

Rust workspace supply-chain defense in 2026 splits cleanly across two complementary tools: **reactive policy & CVE enforcement (`cargo-deny 0.22.3`)** and **proactive cryptographic/human code auditing (`cargo-vet`)**. Late-2026 `cargo-deny` releases (`0.21.0`–`0.22.3`, Nov 16 – Dec 3, 2026) turned waiver hygiene into first-class policy via **expiring ignores**, **edge-capped `ignore.allow` lists**, and **auto-detection of newly patched or withdrawn advisories**. Meanwhile, 2026 empirical data on `cargo-vet` shows **101% year-over-year adoption growth** (408 repositories including Firefox, Chromium, Tauri, and Wasmtime), but exposes acute operational bottlenecks: an average **8,700 LOC/week** review burden, a **29-day median audit-feed lag**, and blind spots in manual auditing of safe-Rust I/O and polymorphic `unsafe` trait contracts.

## `cargo-deny` (`0.21.0` -> `0.22.3`, Nov–Dec 2026) Policy Engineering

`cargo-deny` validates four dimensions of a `Cargo.lock` dependency graph—**advisories** (RustSec), **licenses** (SPDX), **bans** (duplicates, wildcards, build scripts), and **sources** (registries, git URLs). Its late-2026 releases closed the most common CI-rot failure mode—stale, unbounded CVE ignores:

| Release                 | Date                 | High-Impact Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| :---------------------- | :------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`0.21.0`**            | Nov 16, 2026         | Added `advisories.ignore-expiry` (global duration or absolute date) & per-ignore `advisories.ignore.expiry`; added `advisories.ignore.allow` (restricts which `PackageSpec` dependents may pull in an ignored vulnerable crate so graph blast radius cannot grow silently); added `.config/deny.toml` discovery, `unmatched-allow-build-script` / `allowed-crate-without-build-script`, dependency-cycle stack-overflow fix, and actionable `cargo update -p` gating |
| **`0.22.0`**            | Nov 19, 2026         | Added `advisory-withdrawn` diagnostic (distinguishes withdrawn RustSec records from absent crates); changed `advisories.unmaintained` default scope from `all` to `workspace` (reducing transitive noise)                                                                                                                                                                                                                                                            |
| **`0.22.1`**            | Nov 24, 2026         | Added `advisories.patched` diagnostic (warns/errors as soon as a semver-compatible fix exists for an ignored advisory); fixed multi-version advisory scoping, consistent exit codes across output formats, and source-replacement unused-dep false positives                                                                                                                                                                                                         |
| **`0.22.2` / `0.22.3`** | Nov 27 / Dec 3, 2026 | Hardened `PackageSpec` / cannot-be-a-base URL validation; removed intentional panic on cached-index yank deserialization failures and updated `tame-index`                                                                                                                                                                                                                                                                                                           |

## `cargo-vet` in 2026: Empirical Adoption vs. Review Bottlenecks

Built by Mozilla, `cargo-vet` enforces that every third-party crate version in `Cargo.lock` is either **audited** (full or incremental delta audit under criteria such as `safe-to-run` and `safe-to-deploy`) or explicitly **exempted** in `supply-chain/config.toml`. Organizations share signed/versioned audit TOML feeds (Mozilla, Google, Bytecode Alliance, etc.).

An August 2026 ecosystem study by Light Squares analyzing **408 `cargo-vet` repositories** and **9 official audit feeds (~7,000 audits covering ~1,900 crates)** quantified both its momentum and its structural friction:

- **Adoption**: Grew **101% in 2026**, with **326 of 408** projects importing at least one external audit feed.
- **Review Burden**: An average active repository faces **8,700 lines of code per week** of dependency delta review—pushing teams toward rubber-stamping or permanent exemptions. Only **SecureDrop** operated at scale with **zero exemptions** (47 internal audits + 6 imported feeds).
- **Feed Lag & Security-Fix Gap**: Public audit feeds lag crates.io releases by a **median of 29 days**. Critically, for published RustSec vulnerabilities, an upstream audit of the patched version existed in only **29%** of cases when projects shipped the fix (31% were audited later, and **40%** never received an audit at all)—meaning strict `cargo-vet` gates can paradoxically slow down emergency CVE patching unless paired with temporary exemptions.

## Beyond `unsafe`: Why Manual Auditing Fails on Safe Rust (`arXiv:2602.06466v1`)

A February 2026 paper (_Auditing Rust Crates Effectively_) demonstrated two fundamental limits of naive grep/manual `cargo-vet` reviews:

1. **Ambient Capabilities in Safe Rust**: Crates advertising `#![forbid(unsafe_code)]` (e.g., `axum`) still depend on transitive crates like `hyper` (~160,000 LOC across 30 crates) that invoke `std::net` or `std::fs` through completely safe functions (such as `bind()` wrapping `AddrIncoming::new()`). Auditing only `unsafe` blocks misses exfiltration, socket binding, and filesystem tampering.
2. **Polymorphic `unsafe` Trait Contracts**: In traits like `tracing_core::Subscriber::downcast_raw`, the default implementation is safe, so `downcast_ref` looks benign—yet soundness depends on auditing _every_ downstream `impl` of that trait across the dependency graph.

## Relevance to `developing-today/code`

Neither tool alone is sufficient for a fast-moving Rust monorepo like `developing-today/code` (`id`, `fleet`, `launchpad`, `super`):

- **Default Hard Gate**: Run **`cargo-deny 0.22.3+`** in CI with `advisories.ignore-expiry`, `advisories.ignore.allow`, `advisories.patched = "deny"`, and `allow-build-scripts` checks to keep waivers time-bounded and blast-radius-capped.
- **Selective Proactive Layer**: Pair `cargo-deny` with **`cargo-vet`** scoped to security-critical leaf/crypto/network crates (importing Mozilla, Google, and Bytecode Alliance feeds) plus **`cargo-auditable`** binary SBOM embedding so production binaries remain traceable without stalling routine crate updates behind 29-day feed lag.

## Related Research

- Starter synthesis: [Layered Rust Supply-Chain CI (`cargo-deny 0.22.3`, Selective `cargo-vet` & `cargo-auditable`) for `developing-today/code`](./layered-rust-supply-chain-ci-cargo-deny-0223-selective-cargo-vet-and-cargo-auditable-for-developing-today-code-2026.md)
- Binary SBOM & static linking: [Rust `musl` Static Linking, `mimalloc` & `cargo-auditable` Supply-Chain Builds](./rust-musl-static-linking-mimalloc-allocator-and-cargo-auditable-supply-chain-builds-2026.md)
- Companion Rust CI gates: [`cargo-semver-checks` (`v0.52`)](./cargo-semver-checks-v052-2025-2026-trustfall-rustdoc-json-type-lints-and-cargo-merge-2026.md) and [`cargo-nextest` (`0.9.152`, `RUSTSEC-2026-0412`)](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
