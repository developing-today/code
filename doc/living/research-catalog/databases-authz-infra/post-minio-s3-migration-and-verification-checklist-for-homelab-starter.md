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
