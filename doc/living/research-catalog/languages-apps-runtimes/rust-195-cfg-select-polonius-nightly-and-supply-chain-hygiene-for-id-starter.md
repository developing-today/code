# Rust 1.95 cfg_select!, Nightly Borrow Checker & Supply-Chain Hygiene for id (Starter Draft)

- **Slug**: `rust-195-cfg-select-polonius-nightly-and-supply-chain-hygiene-for-id-starter`
- **Category**: Rust Workspace Hygiene & Security
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Rust 1.95 to 1.100.1 (Apr–Nov 2026): cfg_select!, if-let Match Guards, Nightly Next-Gen Borrow Checker & crates.io Security](./rust-195-to-1100-cfg-select-if-let-guards-nightly-borrow-checker-and-crates-io-security-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Apply 2026 Rust ergonomics and supply-chain lessons across `developing-today/code`:

1. **Replace `cfg-if` with `cfg_select!`**: Audit platform-conditional Rust crates and migrate to built-in `cfg_select!` (`1.95+`) to trim transitive dependencies.
2. **Harden Dependency Gates**: Enforce Cargo publish-age cooldowns and `cargo-deny` advisories in CI following the 2026 crates.io security updates.
