# SPIFFE & SPIRE (v1.15–v1.17.0, 2026): Cryptographic Workload Identity, Post-Quantum ML-DSA, `SO_PEERPIDFD`, and Experimental WIT-SVIDs

- **Status**: `r2` (Deep Research)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [SPIFFE Federation & Nested SPIRE Topologies for Homelab & Multi-Cluster Fleet (Starter)](./spiffe-federation-and-nested-spire-homelab-starter.md)
  - [CockroachDB 26.4 SPIFFE Identity vs Spanner for Fleet](../infra-and-databases/cockroachdb-264-spiffe-identity-vs-spanner-for-fleet.md)
  - [OpenBao & Vault Secrets on Kubernetes & Talos](../software-tools/openbao-vault-kubernetes-talos-secrets.md)

## 1. Executive Summary & Scope

SPIFFE (Secure Production Identity Framework For Everyone) is the CNCF Graduated standard for platform-agnostic cryptographic workload identity (`spiffe://<trust-domain>/<path>`), and SPIRE (SPIFFE Runtime Environment) is its reference implementation. Across 2026 (`v1.15.1` through **`v1.17.0`**, released December 21–23, 2026), SPIRE underwent major cryptographic and kernel-hardening upgrades: shifting default keys from `ec-p256` to **`ec-p384`**, introducing Post-Quantum Cryptography (**`ML-DSA-44`/`65`/`87`**) across disk, memory, and AWS KMS KeyManagers, adding **Linux `SO_PEERPIDFD`** workload tracking (eliminating PID-reuse races and enabling gVisor attestation), launching experimental **WIT-SVID** (Workload Identity Token) support, and shipping a native Kubernetes `ClusterTrustBundle` BundlePublisher.

## 2. Architecture & Design Mechanics

- **Two-Stage Attestation (Node + Workload)**:
  1. **Node Attestation**: Each node runs a `spire-agent` DaemonSet/systemd service that proves node identity to `spire-server` via platform plugins (`k8s_psat` Projected Service Account Tokens, `tpm_devid` hardware TPM 2.0—improved with ECC storage parents in `v1.16.1` `#7329`, `x509pop`, `sshpop`, `aws_iid`, `azure_imds`).
  2. **Workload Attestation**: When a pod or local process connects to the agent's Unix domain socket (Workload API / Envoy SDS v3), `spire-agent` inspects kernel peer credentials (`SO_PEERPIDFD` in `v1.17.0` `#7499` on supported Linux kernels), cgroup container IDs, Kubernetes pod metadata, or OCI 1.1 Sigstore referrer signatures (`v1.16.1` `#7394`), issuing short-lived auto-rotated SVIDs without static secrets.
- **SVID Formats**:
  - **X.509-SVID**: Short-lived mTLS certificates carrying the SPIFFE ID in the URI SAN, rotated automatically via Workload API or Envoy SDS.
  - **JWT-SVID**: Signed JWTs for L7/HTTP APIs and cloud IAM federation (now defaulting to `ES384` in `v1.17.0`).
  - **WIT-SVID (Experimental, `v1.16.0`–`v1.17.0`)**: Emerging SPIFFE Workload Identity Token format (incubating standard) with dedicated agent caching, CLI (`spire-agent api fetch wit`), and per-entry `wit_svid_ttl` (`v1.17.0` `#7538`).
- **Control Plane & Storage**: `spire-server` runs HA (e.g., Kubernetes StatefulSet) backed by PostgreSQL/MySQL/SQLite (`v1.16.1` added experimental `sql_v2` GORM v2 datastore) and publishes trust bundles via `BundlePublisher` plugins (`k8s_clustertrustbundle` in `v1.16.1` `#7411`, `k8s_configmap`, S3/GCS/Azure Blob OIDC JWKS, or OIDC Discovery Provider `/spiffe/bundle` in `v1.17.0` `#7508`).

## 3. History & 2026 Release Evolution

- **`v1.15.1`–`v1.15.5` (May–Oct 2026)**:
  - `v1.15.1` (May 28, 2026): Patched critical `azure_imds` PKCS7 certificate-bag signer forgery vulnerability.
  - `v1.15.2` (Jul 9, 2026): Introduced the **SPIFFE Broker API** (`#6915`), experimental per-caller Workload API/SDS rate limiting (`#6724`), PQC curves (`#6999`), and cgroup-first container ID detection (`#7060`).
  - `v1.15.3` (Aug 21, 2026): Added `trust_bundle_spiffe_workload_api` (`#7148`) simplifying nested SPIRE agent bootstrapping, Slurm workload attestor (`#7160`), and `use_pod_uid_for_agent_id` in `k8s_psat` (`#7123`).
  - `v1.15.4`–`v1.15.5` (Oct 15–20, 2026): Hardened PROXY protocol (TCP-only), fixed Envoy SDS v3 empty-version crash, and bumped Go to `1.26.10` for `CVE-2026-111943`.
- **`v1.16.0` (Nov 5, 2026)**:
  - Added experimental **WIT-SVID** support (`enable_wit_svids`), `kmip` KeyManager (`#7235`), experimental `use_xds` server resolution (`#7256`), and `ca_journals.journal_id` schema migration (`#7290`).
  - **Breaking Security Hardening**: Enforced that agent SPIFFE IDs must reside under `/spire/agent` (`#7314`), removed the forgeable `mountinfo` container-locator fallback (`#7288`), and required `k8s_psat` pod UID matching (`#7117`).
- **`v1.16.1` (Dec 14, 2026)**:
  - Added `k8s_clustertrustbundle` BundlePublisher (`#7411`), **post-quantum `ml-dsa-44`/`65`/`87`** key types in disk/memory KeyManagers (`#7436`), OCI 1.1 referrer Sigstore verification (`#7394`), experimental YAML config (`#7421`), and experimental `sql_v2` datastore.
- **`v1.17.0` (Dec 21–23, 2026)**:
  - Switched default ECDSA curve from `ec-p256` to **`ec-p384`** (`ES384` for JWT/WIT-SVIDs, `#7507`).
  - Extended **`ml-dsa-44`/`65`/`87`** to `aws_kms` KeyManager (`#7530`) with `replica_regions` DR support (`#7262`).
  - Added Linux **`SO_PEERPIDFD`** workload connection tracking (`#7499`) and `allow_pidfd_uid_gid_mismatch` for **gVisor** (`#7533`).
  - Added `wit_svid_ttl` entry support (`#7538`) and `/spiffe/bundle` on OIDC Discovery Provider (`#7508`).

## 4. Design Trade-Offs & Failure Modes

| Dimension                           | Strength                                                                          | Trade-Off / Failure Mode                                                                                                                                       |
| :---------------------------------- | :-------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Short-Lived Auto-Rotated SVIDs**  | Eliminates static API keys/long-lived certs; limits blast radius to minutes/hours | Control-plane outage longer than SVID TTL halts new mTLS handshakes; requires HA `spire-server` + Postgres + CA rotation alerts (`v1.17.0` `ca` alert `#7509`) |
| **Default `ec-p384` (`v1.17.0`)**   | Stronger cryptographic margin out of the box                                      | Legacy downstream verifiers hardcoded to `ES256`/`P-256` may reject newly rotated keys unless `ca_key_type`/`jwt_key_type` is pinned to `ec-p256`              |
| **Post-Quantum `ML-DSA`**           | Forward-looking CNSA 2.0 / NIST FIPS 204 readiness                                | Larger signatures/certs and limited TLS/library verifier support across third-party DBs and proxies; opt-in only for now                                       |
| **Strict Attestation (`v1.16.0+`)** | Closes `mountinfo` spoofing (`#7288`) and agent-ID confusion (`#7314`)            | Upgrading clusters with custom `agent_path_template` or rootless Podman requires explicit config updates before rollout                                        |
| **Kubernetes Integration**          | Native `ClusterTrustBundle`, CSI driver, and Cilium/Envoy SDS hooks               | Adds operational surface (DaemonSet + StatefulSet + DB + federation bundle refresh monitoring) compared to simple cert-manager static secrets                  |

## 5. Benchmarks, Standards & Verification Separation

- **Verified Facts (Primary Sources)**:
  - SPIRE `v1.17.0` (Dec 2026) defaults to `ec-p384`, adds `SO_PEERPIDFD` tracking, `aws_kms` `ML-DSA`, `wit_svid_ttl`, and `/spiffe/bundle` on OIDC Discovery; `v1.16.1` added `k8s_clustertrustbundle`, disk/memory `ML-DSA`, and OCI 1.1 Sigstore verification ([spiffe/spire GitHub Releases](https://github.com/spiffe/spire/releases)).
  - Security fixes in `v1.15.1` (`azure_imds` PKCS7 forgery), `v1.15.4` (PROXY protocol & SDS v3 crash), `v1.15.5` (`CVE-2026-111943`), and `v1.16.0` (`mountinfo` removal) are directly verified in official release notes.
- **Third-Party / Vendor Claims**:
  - Blog-cited SentinelOne Nov 2025 statistics (99% credential lifetime reduction, 80% audit time decrease) ([Medium summary](https://medium.com/@santoshbaruah/zero-trust-in-kubernetes-is-not-just-mtls-and-99-of-production-clusters-are-getting-it-wrong-b6443cddffc1)) are secondary marketing figures and should not be treated as controlled empirical benchmarks.
- **Speculation / Open Questions**:
  - Final ratification timeline of the incubating **WIT-SVID** specification and broad database-driver support for `ML-DSA` X.509-SVIDs remain evolving as of late 2026.

## 6. Cross-Platform, Wasm & Android Implications

- **Talos Linux & Immutable K8s Nodes**: SPIRE runs cleanly on Talos Linux via `k8s_psat` + `tpm_devid` (using hardware TPM 2.0 on bare-metal Threadripper/homelab nodes) and mounts Workload API sockets into pods via `spiffe-csi-driver` without requiring writable host root filesystems. `v1.17.0`'s `SO_PEERPIDFD` works automatically on modern Talos kernels.
- **Wasm / Cloudflare Workers / Android**: Browser/Wasm and Cloudflare Workers cannot connect to a local Unix domain socket Workload API; they consume SPIFFE identities indirectly by validating **JWT-SVIDs** against SPIRE's OIDC Discovery Provider (`jwks_uri` / `/spiffe/bundle`) or exchanging OIDC tokens at an edge gateway. Android devices generally use hardware-backed keystore attestation / OAuth2 rather than running `spire-agent`.

## 7. Relevance to `developing-today/code` (`Fleet`, `Super`, `id`, Talos, CockroachDB, Cilium)

- **Zero-Secret Database & Mesh AuthN**: Directly powers **CockroachDB 26.4 SPIFFE authentication**, **Cilium** mutual authentication, and **OpenBao** JWT/cert auth on Talos Linux—eliminating static DB passwords and manual TLS cert rotation across `Fleet` and `Super`.
- **AuthN -> AuthZ Bridge**: Establishes verified cryptographic caller identity (`spiffe://fleet.developing.today/ns/super/sa/api`) that feeds directly into **Cerbos**, **SpiceDB**, or **OpenFGA** authorization checks.
- **Homelab Hardware Root of Trust**: `tpm_devid` (with `v1.16.1`'s faster ECC storage parent) lets bare-metal homelab Threadripper nodes attest into the same SPIRE trust domain as cloud nodes via SPIFFE federation.

## 8. Primary Citations

1. [spiffe/spire Official GitHub Releases (`v1.15.1`–`v1.17.0`)](https://github.com/spiffe/spire/releases)
2. [Zero Trust in Kubernetes with SPIFFE/SPIRE Overview (Feb 2026)](https://medium.com/@santoshbaruah/zero-trust-in-kubernetes-is-not-just-mtls-and-99-of-production-clusters-are-getting-it-wrong-b6443cddffc1)
3. [WIT-SVID & Agentic Multi-Layer Verification Notes (Dec 2026)](https://note.com/yuji_yasuno/n/n45ad5c8386ee?hl=en)
