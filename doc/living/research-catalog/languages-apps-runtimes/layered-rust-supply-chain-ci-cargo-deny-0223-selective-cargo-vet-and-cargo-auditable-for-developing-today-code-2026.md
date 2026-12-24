# Layered Rust Supply-Chain CI (`cargo-deny 0.22.3`, Selective `cargo-vet` & `cargo-auditable`) for `developing-today/code`

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b045`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`

## Core Question

How should `developing-today/code` combine **`cargo-deny 0.22.3`**, **`cargo-vet`**, and **`cargo-auditable`** so CI enforces tight vulnerability, license, and build-script hygiene without inheriting `cargo-vet`'s 29-day audit-feed lag and 8,700 LOC/week review burden?

## Recommended 3-Layer CI Design

1. **Layer 1 — Mandatory Hard Gate (`cargo-deny 0.22.3+`)**: Store config in `.config/deny.toml` with `advisories.ignore-expiry` (e.g., 30-day cap), `advisories.ignore.allow` (pinning exact affected workspace crates), `advisories.patched = "deny"`, `advisories.unmaintained = "workspace"`, and explicit `allow-build-scripts` hygiene (`unmatched-allow-build-script`).
2. **Layer 2 — Selective Proactive Auditing (`cargo-vet`)**: Import Mozilla, Google, and Bytecode Alliance feeds for core crypto/auth/network crates (`id`, `fleet`), permitting time-bounded exemptions when patching urgent RustSec advisories ahead of the 29-day median feed lag.
3. **Layer 3 — Embedded Binary Provenance (`cargo-auditable`)**: Embed compressed dependency trees in release binaries so deployed `fleet` and `id` artifacts remain auditable post-build.

## Related Research

- Primary deep dive: [`cargo-deny` (`0.21.0`–`0.22.3`) & `cargo-vet` (2025–2026)](./cargo-deny-021-to-0223-and-cargo-vet-2026-rust-supply-chain-expiry-waivers-audit-feed-lag-and-safe-io-limits-2026.md)
- Binary provenance & CI companions: [Rust `musl` Static Linking & `cargo-auditable`](./rust-musl-static-linking-mimalloc-allocator-and-cargo-auditable-supply-chain-builds-2026.md) and [`cargo-semver-checks` (`v0.52`)](./cargo-semver-checks-v052-2025-2026-trustfall-rustdoc-json-type-lints-and-cargo-merge-2026.md)
