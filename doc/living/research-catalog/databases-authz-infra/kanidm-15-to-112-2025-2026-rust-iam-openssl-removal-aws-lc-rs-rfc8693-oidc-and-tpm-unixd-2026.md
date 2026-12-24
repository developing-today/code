# Kanidm (`1.5.0`–`1.12.0`, 2025–2026): Pure-Rust Identity Management, OpenSSL Removal (`aws-lc-rs`), RFC 8693 OIDC & TPM `unixd`

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`lane4-b047`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [kanidm/kanidm `RELEASE_NOTES.md` (`1.1`–`1.12.0`, Nov 1, 2026)](https://github.com/kanidm/kanidm/blob/master/RELEASE_NOTES.md)
  - [Lib.rs — `kanidm_client` Crate Release History](https://lib.rs/crates/kanidm_client)
  - [kanidm/compact-jwt Commit & Release History](https://github.com/kanidm/compact-jwt/commits)

## Executive Summary

**Kanidm** is an opinionated, memory-safe Rust Identity Management (IdM) server combining OAuth2/OIDC, WebAuthn/Passkeys, LDAP (read-only/compat), RADIUS, and Linux/FreeBSD/macOS PAM/NSS (`kanidm-unixd`) on top of an embedded transactional directory (`concread` + SQLite). Across its quarterly 2025–2026 release cadence—**`1.5.0` (Feb 9, 2025)** through **`1.12.0` (Nov 1, 2026)**—Kanidm reached a major security milestone in **`1.10.0` (May 1, 2026)** by **completely removing OpenSSL** in favor of RustCrypto and Rustls (`aws-lc-rs`), while adding **RFC 8693 OIDC Token Exchange** for service accounts, hardware TPM support in `kanidm-unixd`, AES-256-GCM OAuth2 encryption, email account recovery, and self-service account signup.

## 2025–2026 Quarterly Release Progression

| Release               | Date                | Key Engineering & Security Milestones                                                                                                                                                                                                                                                                                     |
| :-------------------- | :------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`1.5.0`–`1.7.0`**   | Feb–Aug 2025        | Hardware TPM support and async tasks in `kanidm-unixd`; `concread` non-blocking read transactions; PIV authentication foundations; enum-based internal attribute representation (lower RAM); max 48 active sessions per account; Axum upgrade                                                                             |
| **`1.8.0`–`1.9.0`**   | Oct 2025 – Feb 2026 | Persistent `unixd` NSS connections (`#3921`) & offline road-warrior auth (`#3934`); RFC 8693 OIDC Token Exchange for service accounts; SCIM batch migration framework; OpenAPI-generated Python client; OIDC `max-age` and `prompt=login` (`#4336`)                                                                       |
| **`1.10.0`–`1.11.0`** | May 1 – Aug 1, 2026 | **Complete OpenSSL removal** (RustCrypto + Rustls with `aws-lc-rs`); `kanidm-unixd` bind-mount home mapping (alternative to symlinks); opt-in email account recovery                                                                                                                                                      |
| **`1.12.0`**          | Nov 1, 2026         | Account signup feature (`#4625`); OAuth2 upgraded from AES-128-GCM to **AES-256-GCM** with key-rotation docs (`#4588`); configurable HTTP protocol versions (`#4543`); LDAP abandon request (`#4654`); FreeBSD/macOS `pam.h` fixes (`#4568`); medium-severity security fix resetting LDAP bind state on failure (`#4569`) |

## Architectural Strengths & Trade-Offs

1. **Zero-OpenSSL Rust Cryptography (`1.10.0+`)**: Dropping OpenSSL removes a perennial C-ABI and CVE surface across Linux/BSD/Nix deployments, aligning Kanidm with Rustls + `aws-lc-rs` and minimal `compact-jwt` OIDC signing.
2. **Passkey-First Authentication**: Kanidm deprecated legacy U2F/Security Key second-factor flows in favor of FIDO2/Passkeys, pairing WebAuthn for human users with **RFC 8693 Token Exchange** for service accounts and **TPM-backed offline auth** for Linux/FreeBSD/macOS laptops via `kanidm-unixd`.
3. **Strict Operational Guardrails**: Kanidm intentionally enforces **same-version backup/restore** and step-by-step minor upgrades (no multi-major skipping), and keeps authorization coarse-grained (groups/RBAC + OIDC scopes) rather than attempting fine-grained graph ReBAC.

## Relevance to `developing-today/code`

Kanidm `1.12.0` is an ideal Rust-native **human + host AuthN plane** (OIDC, Passkeys, SSH/PAM, service-account RFC 8693 exchange) for homelab and `fleet` services—cleanly separating authentication from **SPIFFE/SPIRE** (workload mTLS) and **SpiceDB / OpenFGA** (fine-grained Zanzibar ReBAC).

## Related Research

- Starter synthesis: [Kanidm `1.12` OIDC + SpiceDB/OpenFGA & SPIFFE Auth Boundary for `fleet` & Homelab](./kanidm-112-oidc-plus-spicedb-openfga-and-spiffe-auth-boundary-for-fleet-and-homelab-2026.md)
- ReBAC AuthZ plane: [OpenFGA (CNCF Incubating) & SpiceDB Comparison (2025–2026)](./openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026.md)
- Workload identity & policy: [SPIFFE/SPIRE Workload Identity on K8s & Talos](./spiffe-spire-workload-identity-k8s-talos-2026.md) and [OPA `v1`–`v1.23`](./opa-v1-to-v123-rego-v1-wasm-compiler-partial-eval-and-2026-advisories-2026.md)
