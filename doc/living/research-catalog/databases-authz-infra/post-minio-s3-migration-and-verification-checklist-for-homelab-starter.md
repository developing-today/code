# Post-MinIO S3 Migration & Verification Checklist for Homelab & Fleet (Starter Draft)

- **Slug**: `post-minio-s3-migration-and-verification-checklist-for-homelab-starter`
- **Category**: Homelab Storage & Migration Runbooks
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [MinIO 2026 Archival Fallout & Self-Hosted S3 Migration Playbook (2026)](./minio-2026-archival-fallout-and-self-hosted-s3-migration-playbook-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Standardize a repeatable post-MinIO cutover checklist for homelab and `fleet`:

1. Select **Garage** (small geo/homelab), **SeaweedFS** (single-to-multi-node VPS), or **RustFS 1.0+** (lakehouse S3) paired with **Cloudflare R2** for zero-egress cloud backups.
2. Enforce `rclone sync` + object-count/byte-size parity verification + conditional-write smoke tests before retiring any legacy MinIO instance.

## Living Roc Host ABI Cross-Reference

Homelab object-storage migrations backing `fleet` and `id` world services under `pkgs/id/` serve hosts implementing the living Roc host ABI contracts audited at `1b437278650f`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
