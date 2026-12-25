# `cargo-semver-checks` v0.52 CI Gate for `developing-today/code` Workspace Crates (Starter Draft)

- **Slug**: `cargo-semver-checks-v052-ci-gate-for-developing-today-code-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter draft — queued for `r2` CI integration plan)
- **Created**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related Articles**:
  - [`cargo-semver-checks` v0.52.0 Trustfall, Rustdoc JSON & Cargo Merge](./cargo-semver-checks-v052-2025-2026-trustfall-rustdoc-json-type-lints-and-cargo-merge-2026.md)
  - [`cargo-nextest` 0.9.150–0.9.152 & `RUSTSEC-2026-0412`](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
  - [Rust 1.90–1.92 Default `rust-lld` & Workspace Publish](./rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md)

## Research Questions for `r2`

1. **Workspace Baseline Execution**: Test `cargo semver-checks --baseline-rev origin/main` inside our Nix flake shell to verify rustdoc JSON generation speed and symlink handling (`v0.52.0`).
2. **Crate Scope**: Identify which `developing-today/code` library crates (`id` core, ROC Arcade host ABI) should run SemVer checks as blocking vs. advisory PR gates.
3. **False-Positive Audit**: Check whether cross-crate `pub use` re-exports in our workspace trigger known false positives before enabling strict failure mode.
