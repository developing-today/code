# Kanidm `1.12` OIDC + SpiceDB/OpenFGA & SPIFFE Auth Boundary for `fleet` & Homelab

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`lane4-b047`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`

## Core Question

How should `developing-today/code` partition identity responsibilities across **Kanidm `1.12.0`** (human/host AuthN + OIDC + Passkeys), **SPIFFE/SPIRE** (workload mTLS), and **SpiceDB / OpenFGA** (fine-grained Zanzibar ReBAC)?

## Proposed Plane Split

1. **Human & Host AuthN (`Kanidm 1.12.0`)**: Passkey/WebAuthn login, zero-OpenSSL (`aws-lc-rs`) OIDC issuer (AES-256-GCM), `kanidm-unixd` TPM-backed SSH/PAM for homelab nodes, and RFC 8693 Token Exchange for CLI/service bots.
2. **Workload-to-Workload AuthN (`SPIFFE/SPIRE`)**: Short-lived X.509 SVIDs across Talos/Kubernetes and `fleet` services so east-west traffic never depends on long-lived OAuth secrets.
3. **Fine-Grained AuthZ (`SpiceDB` / `OpenFGA` + `OPA`)**: Evaluate object-level relationships (repos, documents, rooms, tenant ACLs) outside Kanidm's directory so Kanidm stays lean and fast.

## Related Research

- Primary deep dive: [Kanidm (`1.5.0`–`1.12.0`, 2025–2026)](./kanidm-15-to-112-2025-2026-rust-iam-openssl-removal-aws-lc-rs-rfc8693-oidc-and-tpm-unixd-2026.md)
- Companion planes: [OpenFGA & SpiceDB Comparison](./openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026.md) and [SPIFFE/SPIRE Workload Identity on K8s & Talos](./spiffe-spire-workload-identity-k8s-talos-2026.md)
