# Research Library Lane 4 — Batch 047 Status (`lane4-b047`)

- **Series ID**: `research-library-lane4-b047-v1`
- **Lane**: Lane 4 — Databases, AuthZ & Infra
- **Date**: 2026-12-23
- **Base SHA**: `d95636ee825c995d7e22b09b6b67fc4a2cf31f60`
- **Tracking**: `Refs #20785`
- **Next Lane 4 Batch**: `lane4-b048`

## Batch 047 Deliverables (7 Files, 100% File-Disjoint)

### `r2` Deep Dives (3)

1. [Kanidm (`1.5.0`–`1.12.0`, 2025–2026): Pure-Rust Identity Management, OpenSSL Removal (`aws-lc-rs`), RFC 8693 OIDC & TPM `unixd`](./databases-authz-infra/kanidm-15-to-112-2025-2026-rust-iam-openssl-removal-aws-lc-rs-rfc8693-oidc-and-tpm-unixd-2026.md)
2. [Garage S3 (`v2.0`–`v2.6.0`, 2025–2026): CRDT Geo-Distributed Object Storage, LMDB Metadata, Replication Trade-Offs & Post-MinIO Alternatives](./databases-authz-infra/garage-s3-v20-to-v260-2025-2026-crdt-geo-distributed-object-storage-lmdb-replication-tradeoffs-and-rustfs-versitygw-2026.md)
3. [Incus (`7.8`, Dec 2026) & IncusOS (2025–2026): Immutable API-Driven Hypervisor, LINSTOR Storage Driver, Per-Direction OVN ACLs & Managed Routed Networks](./databases-authz-infra/incus-78-and-incusos-2025-2026-immutable-hypervisor-linstor-driver-ovn-acls-and-routed-networks-2026.md)

### `r1` Starter Syntheses (3, Bidirectionally Cross-Linked)

1. [Kanidm `1.12` OIDC + SpiceDB/OpenFGA & SPIFFE Auth Boundary for `fleet` & Homelab](./databases-authz-infra/kanidm-112-oidc-plus-spicedb-openfga-and-spiffe-auth-boundary-for-fleet-and-homelab-2026.md)
2. [Garage `v2.6` vs. RustFS, VersityGW & Cloudflare R2 for Homelab & `fleet` Object Storage](./databases-authz-infra/garage-v26-vs-rustfs-versitygw-and-cloudflare-r2-for-homelab-and-fleet-object-storage-2026.md)
3. [IncusOS + LINSTOR vs. Talos Linux & XCP-ng for Threadripper Homelab](./databases-authz-infra/incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md)

## Static Audit Checklist

- [x] Verified zero catalog overlap against `origin/main` (`d95636ee825c995d7e22b09b6b67fc4a2cf31f60`)
- [x] All relative Markdown links verified on disk against `origin/main` + batch files
- [x] `git diff --cached --check` clean (no whitespace or conflict-marker issues)
- [x] DCO `Signed-off-by` and additive `Refs #20785` applied (no `Fixes`/`Closes`)
