# Wild 0.10 & cg_clif Local Dev Profile for developing-today/code (Starter Draft)

- **Slug**: `wild-010-and-cg-clif-local-dev-profile-for-developing-today-code-starter`
- **Category**: Rust Workspace Build Speed & Dev Ergonomics
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Wild Linker (0.7–0.10) & rustc_codegen_cranelift vs. lld/mold for Fast Rust Dev Cycles (2026 Refresh)](./wild-linker-and-rustc-codegen-cranelift-vs-lld-mold-rust-dev-cycles-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Benchmark an opt-in fast local dev profile for Rust workspaces in `developing-today/code`:

1. Measure incremental `cargo nextest` rebuild times with `rust-lld` vs. `wild 0.10.0` (on ext4/tmpfs, explicitly warning against BTRFS `target/` mounts).
2. Test nightly `rustc_codegen_cranelift` on core `id` and `fleet` crates while keeping Nix/release builds strictly on LLVM + `rust-lld` + ThinLTO.
