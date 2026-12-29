# `cert-manager` (`v1.18`–`v1.22.0`, 2025–Dec 2026): P-384 Default Curve, ARI, ML-DSA Roadmap, `csi-driver-spiffe` & RFC 8813/8410 Enforcement

- **Slug**: `cert-manager-v118-to-v122-2025-2026`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `lane4-b048` (`research-library-lane4-b048-v1`)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [`cert-manager` v1.22 & `csi-driver-spiffe` vs. SPIRE on Talos Kubernetes](./cert-manager-v122-and-csi-driver-spiffe-vs-spire-on-talos-kubernetes-for-fleet-and-launchpad-2026.md)
  - [SPIFFE / SPIRE Workload Identity on Kubernetes & Talos](./spiffe-spire-workload-identity-k8s-talos-2026.md)
  - [Kanidm (`1.5.0`–`1.12.0`, 2025–2026)](./kanidm-15-to-112-2025-2026-rust-iam-openssl-removal-aws-lc-rs-rfc8693-oidc-and-tpm-unixd-2026.md)

## 1. Executive Summary & Release Evolution (2025–Dec 2026)

**`cert-manager`** is the CNCF Graduated X.509 certificate controller for Kubernetes and OpenShift, automating ACME (Let's Encrypt, Pebble, AWS ACM ACME), Vault, Venafi, and in-cluster CA issuance alongside Gateway API, Ingress, and SPIFFE CSI workload identity ([`cert-manager` Releases](https://github.com/cert-manager/cert-manager/releases), [Supported Releases](https://cert-manager.io/docs/releases/)).

Between `v1.17` (Feb 2025) / `v1.18` (Jun 2025) and **`v1.22.0` (Dec 2026)** (with safe-rollback patch `v1.21.4` on Dec 17, 2026), the project pivoted heavily toward cryptographic agility (P-384 default, ML-DSA post-quantum roadmap), ACME Renewal Information (ARI) for mass-revocation resilience, and strict RFC/webhook validation that eliminates silent misconfigurations ([Release 1.22 Notes](https://cert-manager.io/docs/releases/release-notes/release-notes-1.22/)).

## 2. Architecture & `v1.21`–`v1.22` Technical Changes

### 2.1 Default ECDSA Curve Shift: P-256 → P-384 & ML-DSA Roadmap (`v1.22`)

In `v1.22.0`, any `Certificate` specifying `spec.privateKey.algorithm: ECDSA` without an explicit `spec.privateKey.size` now defaults to **P-384** instead of P-256 (`#9685`), aligning with Chrome's announced CA P-256 distrust trajectory ([Release 1.22 Notes](https://cert-manager.io/docs/releases/release-notes/release-notes-1.22/)).

- **Non-Disruptive Cutover**: Upgrading does **not** trigger an immediate reissue storm; existing P-256 secrets remain `Ready` and migrate to P-384 at their next scheduled renewal.
- **Safe Rollback Path**: `v1.21.4` was explicitly shipped on Dec 17, 2026 so clusters rolling back from `v1.22` accept P-384 keys when `size` is unset ([`cert-manager` Releases](https://github.com/cert-manager/cert-manager/releases)).
- **Post-Quantum Direction**: The `v1.22` release notes explicitly frame P-384 as a stop-gap ahead of **ML-DSA** post-quantum signatures.

### 2.2 RFC 8813 & RFC 8410 Key Usage Compliance (`#9599`)

Previously, `cert-manager` requested both `digital signature` and `key encipherment` on ECDSA and Ed25519 CSRs when `spec.usages` was omitted — violating RFC 8813 and RFC 8410 and causing strict CAs like AWS Certificate Manager to reject requests. `v1.22` requests **only `digital signature`** by default for ECDSA/Ed25519 keys ([Upgrading v1.21 → v1.22](https://cert-manager.io/docs/releases/upgrading/upgrading-1.21-1.22/)).

### 2.3 ACME Renewal Information (ARI) & DNS-01 Hardening

- **Per-Issuer ARI Control (`#9060`, `#9203`)**: Under the alpha `ACMEUseARI` feature gate, ACME issuers now support `renewalInformationSource: ARI | None` and record `status.acme.ari.certID`, enabling automated early renewal when a CA flags an imminent mass revocation ([`cert-manager` Releases](https://github.com/cert-manager/cert-manager/releases)).
- **Per-Solver DNS-01 Nameservers (`#8766`)**: Individual DNS-01 solvers can override the global `--dns01-recursive-nameservers` flag with plain DNS or **DNS-over-HTTPS (DoH)** endpoints — ideal for split-horizon homelab + Cloudflare DNS-01 setups.
- **Wildcard CNAME Delegation Fix (`#8639`)**: `cnameStrategy: Follow` no longer follows a CNAME synthesized by a wildcard record (`*.example.com`); operators must create an explicit CNAME at `_acme-challenge.<domain>` pointing to a distinct target.
- **HTTP-01 Solver Isolation (`#8976`, `#9428`)**: Solver pods support configurable `runtimeClassName` (useful for gVisor/Kata sandboxing) and inherit the controller's `--logging-format` (note: pinned solver images older than `v1.22` crash-loop if non-default JSON logging is enabled).

### 2.4 Stricter Webhook & PEM Validation (`v1.22`)

`v1.22` hardens the admission webhook and PEM parsers to reject broken specs up front:

- Rejects duplicate `dnsNames` / `ipAddresses` (`#9322`), effective `renewBefore` under 5 minutes (`#9129`), invalid `nameConstraints` CIDRs (`#9184`), non-positive `renewal.windows` `windowDuration` (`#9109`), and `acmeDNS` combined with another DNS-01 provider (`#9623`).
- Rejects PEM blocks with mismatched labels everywhere `cert-manager` reads them (`#9156`), enforces stricter RFC 4514 parsing on `spec.literalSubject` (`#9127`), adds configurable webhook PEM limits (`#8971`), and bounds the internal DNS cache so it cannot grow unbounded (`#8973`).

### 2.5 Companion Ecosystem: `csi-driver-spiffe` (`v0.10`–`v0.15.1`) & `cmctl`

- **`csi-driver-spiffe`**: Delivers ephemeral, memory-backed SPIFFE X.509 SVIDs directly to pods via a CSI volume without ever writing private keys to Kubernetes `Secret` objects in etcd ([`csi-driver-spiffe` Releases](https://github.com/cert-manager/csi-driver-spiffe/releases), [CyberArk Release Tracker](https://docs.cyberark.com/mis-saas/vaas/k8s-components/c-csispiffe-releases/)). `v0.15.1` (Oct 23, 2026) tracks `cert-manager v1.21.2`, `go-spiffe/v2 v2.9.0`, and Go `1.27.3` (`CVE-2026-111943` + eMudhra CA distrust `GO-2026-6809`).
- **`cmctl`**: Updated to Go `1.27.3` in Oct 2026 to distrust compromised eMudhra intermediate CAs (`GO-2026-6809`) and harden `cmctl inspect secret` ([`cmctl` Releases](https://github.com/cert-manager/cmctl/releases)).

## 3. Failure Modes, Breaking Changes & Upgrade Hazards

1. **Silent Renewal Failure Against Strict Policies (`v1.22`)**: Any `approver-policy` pinning ECDSA `maxSize: 256` or CA restricting allowed curves (e.g., AWS ACM `AllowedKeyAlgorithms`) will deny P-384 renewals silently until certificates expire unless updated before upgrading ([Upgrading v1.21 → v1.22](https://cert-manager.io/docs/releases/upgrading/upgrading-1.21-1.22/)).
2. **External `issuer-lib` Compatibility (`cert-manager/issuer-lib#572`)**: External issuers calling `CertificateTemplate()` reject ECDSA/Ed25519 CSRs lacking `key encipherment` until upgraded; temporary workaround is setting `spec.usages` explicitly.
3. **RBAC Tightening (`v1.21` / `v1.20.3` / `v1.19.6`)**: Default RBAC removed direct user creation/modification of internal ACME `Order` and `Challenge` CRDs ([Upgrading v1.20 → v1.21](https://cert-manager.io/docs/releases/upgrading/upgrading-1.20-1.21/)).
4. **`csi-driver` vs. `csi-driver-spiffe` Conflict (`#668`)**: Running both CSI drivers simultaneously on the same cluster can conflict; additionally, `csi-driver-spiffe`'s `Bidirectional` mount propagation requires `rshared` host mounts (verify on Talos Linux kubelet extra mounts) and warrants node reboot or manual `umount` upon uninstall ([`csi-driver-spiffe` Releases](https://github.com/cert-manager/csi-driver-spiffe/releases)).
5. **Security Baseline**: `v1.21.4` / `v1.22.0` address `CVE-2026-97054` (`net/http`), while earlier 2026 patches addressed `CVE-2025-68121`, `CVE-2026-27138`, `CVE-2026-27137`, `CVE-2026-27142`, and `CVE-2026-25679`.

## 4. Benchmarks & Resource Overhead

- `cert-manager` is a control-plane Go operator (controller, webhook, cainjector) with negligible data-plane latency impact; the primary scaling bottleneck in large clusters is Kubernetes `Secret` watch/reconcile churn and unbounded DNS-01 caching (the latter explicitly fixed in `v1.22` via `#8973`).
- `v1.22` adds `certmanager_dynamic_serving_ca_expiration_timestamp_seconds` and `certmanager_dynamic_serving_certificate_expiration_timestamp_seconds` metrics so operators can alert on internal webhook/cainjector serving cert health (`#9432`).

## 5. Cross-Platform, Wasm & Android Implications

- **Kubernetes Control Plane Only**: `cert-manager` runs as Linux containers inside Kubernetes (fully compatible with Talos Linux immutable nodes).
- **Client/Edge Compatibility**: P-384 ECDSA certificates are universally supported across modern Android, iOS, browsers, Rustls, and Cloudflare Edge; Ed25519 leaf certificates remain better suited for internal mTLS than public WebPKI.

## 6. Concrete Relevance to `developing-today/code`

- **`fleet` & `launchpad` on Talos Kubernetes**: Use `cert-manager v1.22+` with **Cloudflare DNS-01** and per-solver DoH nameservers (`#8766`) so split-horizon homelab DNS never stalls ACME propagation checks.
- **Internal mTLS (`id` / `super` / `atlas`)**: Pair `cert-manager` + `csi-driver-spiffe` (`v0.15.1+`) for lightweight pod SPIFFE SVIDs when full SPIRE server/agent federation is overkill, while checking Talos `rshared` propagation and avoiding co-installing generic `csi-driver`.
- **GitOps Hygiene**: Audit existing manifests for duplicate `dnsNames`, `literalSubject` RFC 4514 formatting, and `approver-policy` ECDSA key-size caps before bumping to `v1.22`.

## 7. Primary Citations

- [`cert-manager` GitHub Releases (`v1.22`, `v1.21.4`)](https://github.com/cert-manager/cert-manager/releases)
- [`cert-manager` Release 1.22 Notes](https://cert-manager.io/docs/releases/release-notes/release-notes-1.22/)
- [`cert-manager` Upgrading from v1.21 to v1.22](https://cert-manager.io/docs/releases/upgrading/upgrading-1.21-1.22/)
- [`cert-manager` Upgrading from v1.20 to v1.21](https://cert-manager.io/docs/releases/upgrading/upgrading-1.20-1.21/)
- [`cert-manager` Supported Releases](https://cert-manager.io/docs/releases/)
- [`cert-manager/csi-driver-spiffe` Releases](https://github.com/cert-manager/csi-driver-spiffe/releases)
- [CyberArk — CSI Driver for SPIFFE Releases (`v0.9.2`–`v0.15.1`)](https://docs.cyberark.com/mis-saas/vaas/k8s-components/c-csispiffe-releases/)
- [`cert-manager/cmctl` Releases](https://github.com/cert-manager/cmctl/releases)
