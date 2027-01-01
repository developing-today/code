# HashiCorp Nomad (1.10 LTS – 2.1.1, 2025–2026): BSL 1.1, IBM V.M.F Lifecycle Shift, Dynamic Host Volumes, OIDC PKCE/Private Key JWT, Landlock Sandboxing, Multi-Tenant CVEs, and Trade-Offs vs. Talos/Kubernetes, RKE2, and IncusOS for Fleet & Homelab

- **Catalog Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Tracking Reference**: `Refs #20785`
- **Research Date**: `2026-12-30`
- **Scope**: HashiCorp Nomad `1.10.x` LTS (Apr 2025 – Apr 2027), `1.11.x` (Nov 2025 – Oct 2026), and `2.0.0`–`2.1.1` (2026 IBM `V.M.F` cadence); BSL 1.1 licensing vs. open-source orchestrators; Dynamic Host Volumes & Enterprise governance gates; OIDC Private Key JWT & PKCE; Linux Landlock sandboxing & SHA-256 internal crypto modernization; 2025–2026 multi-tenant isolation CVEs (`HCSEC-2026-51`, `HCSEC-2026-22`, `HCSEC-2026-19`, `HCSEC-2026-15`, `CVE-2026-6959`, `CVE-2025-8959`, `HCSEC-2025-04`, `HCSEC-2025-02`); architectural comparison against Talos Linux + Kubernetes 1.38, SUSE RKE2, Firecracker/Cloud Hypervisor, and IncusOS + LINSTOR for `fleet` and Threadripper homelab deployments.

---

## 1. Executive Assessment

HashiCorp Nomad remains the canonical single-binary general-purpose workload orchestrator capable of scheduling containers, raw/exec binaries, Java/QEMU/Firecracker tasks, and batch jobs without Kubernetes control-plane sprawl. Between April 2025 and December 2026, however, Nomad underwent three structural shifts that materially alter its adoption calculus for `fleet` and self-hosted Threadripper homelab clusters:

1. **End of the HashiCorp LTS Era & Transition to IBM `V.M.F` Versioning**: Nomad `1.10.x` (released April 16, 2025; support ending **April 30, 2027**) is explicitly designated the **last HashiCorp Long-Term Support (LTS) release**, while `1.11.x` (released November 11, 2025) reached end of security support on **October 31, 2026** ([Nomad Release Notes](https://developer.hashicorp.com/nomad/docs/release-notes), [Nomad v1.10.x Notes](https://developer.hashicorp.com/nomad/docs/release-notes/v1-10-x), [endoflife.date/nomad](https://endoflife.date/nomad)). Beginning with **Nomad `2.0.0` through `2.1.1` (2026)**, HashiCorp replaced SemVer (`X.Y.Z`) with **IBM's Version-Modification-Fix (`V.M.F`)** model—aligning to Spring (April `V` milestone) and Fall feature releases with monthly maintenance updates.
2. **Enterprise Gating on Core Operational Primitives**: Nomad `1.10.0` introduced **Dynamic Host Volumes**—a major usability leap for stateful local/networked storage without full CSI boilerplate—yet placed namespace capacity quotas, Sentinel policy enforcement on dynamic host volume specs, and namespace/node-pool placement governance behind **Nomad Enterprise** ([Nomad 1.10 Release Blog](https://www.hashicorp.com/en/blog/nomad-1-10-adds-dynamic-host-volumes-extended-oidc-support-and-more)). Combined with HashiCorp's **BSL 1.1** source-available license, CE clusters face both licensing boundaries (comparable to OpenBao's fork motivation documented in [OpenBao 2.4–2.7.3](./openbao-24-to-273-2025-2026-declarative-self-init-namespaces-cel-policies-postgres-ha-and-valkey-plugin-2026.md)) and feature-tier friction for multi-tenant governance.
3. **Recurring Multi-Tenant & Namespace Isolation Advisories (2025–2026)**: Across 2025–2026, Nomad experienced a concentrated wave of namespace-boundary and host-isolation advisories—including `HCSEC-2026-51` / `CVE-2026-102260` (cross-namespace information disclosure across multiple endpoints, fixed in CE `2.1.1` and Enterprise `2.1.0` / `1.11.12` / `1.10.18`), `HCSEC-2026-22` (cross-namespace dynamic host volume claim deletion), `HCSEC-2026-19` (Linux Docker driver host namespace bypass), `HCSEC-2026-15` / `CVE-2026-7474` (dynamic host volume plugin directory path traversal), `CVE-2026-6959` (logging FIFO symlink swap), `CVE-2025-8959` (`go-getter` sandbox escape), `HCSEC-2025-04` / `CVE-2025-1296` (unredacted workload identity/client tokens in audit logs), and `HCSEC-2025-02` (event stream wildcard namespace ACL bypass).

**Bottom Line for `developing-today/code`**: Do **not** displace Talos Linux + Kubernetes 1.38 ([Kubernetes 1.38](./kubernetes-138-the-lotus-of-the-heart-dec-2026-pod-level-resources-dra-partitionable-devices-was-beta-dynamic-containers-and-30-removed-gates-for-talos-and-fleet-2026.md), [Talos 1.15](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md), [Talos 1.16-alpha](./talos-116-alpha-and-omni-1152-dec-2026-ghsa-f8w3-image-pull-policy-uki-disk-guids-kvm-isolation-and-fips-revert-2026.md)) or LINSTOR-backed storage ([LINSTOR 1.35.0–1.35.3 & Piraeus 2.11](./linstor-1350-to-1353-and-piraeus-operator-211-shared-lvm-lvmlockd-thick-snapshots-tls-cert-rotation-and-split-brain-hardening-for-talos-and-xostor-2026.md)) for core `fleet` production orchestration. Nomad remains compelling **only** for tightly scoped single-tenant edge/batch runner pools where non-containerized binary execution (`exec`/`raw_exec`), minimal RAM overhead, or zero-Kubernetes operational simplicity outweighs BSL 1.1 licensing, Enterprise-gated multi-tenant quotas, and the 2026 multi-tenant CVE history.

---

## 2. Release Lifecycle & IBM `V.M.F` Cadence (2025–2026)

| Release Line                | Release Date         | Support / EOL Status (as of Dec 2026)             | Key Milestones & Operational Notes                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| --------------------------- | -------------------- | ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Nomad `1.8.x` (LTS)**     | 2024                 | **EOL** (ended April 30, 2026)                    | Legacy LTS; received `HCSEC-2025-04` fix (`1.8.11`), no longer receives security patches ([endoflife.date/nomad](https://endoflife.date/nomad)).                                                                                                                                                                                                                                                                                                                         |
| **Nomad `1.10.x` (LTS)**    | April 16, 2025       | **Active LTS** (ends **April 30, 2027**)          | Explicitly designated the **last HashiCorp LTS release**. Introduced Dynamic Host Volumes, OIDC PKCE/Private Key JWT, CSI event streams; `1.10.14`–`1.10.18` backported SHA-256 check/rendezvous hashes, Go `1.27.1`, and `HCSEC-2026-51` (Enterprise) ([Nomad v1.10.x Notes](https://developer.hashicorp.com/nomad/docs/release-notes/v1-10-x), [CHANGELOG.md](https://github.com/hashicorp/nomad/blob/main/CHANGELOG.md)).                                             |
| **Nomad `1.11.x`**          | November 11, 2025    | **EOL** (security support ended October 31, 2026) | Short-lived non-LTS minor; received Enterprise `1.11.12` fix for `HCSEC-2026-51` right at EOL boundary ([endoflife.date/nomad](https://endoflife.date/nomad)).                                                                                                                                                                                                                                                                                                           |
| **Nomad `2.0.0` – `2.1.1`** | 2026 (Spring / Fall) | **Active** (`V.M.F` IBM lifecycle)                | Transitioned from SemVer (`X.Y.Z`) to IBM **Version-Modification-Fix (`V.M.F`)**: Spring (April `V`) and Fall (`M`) feature releases plus monthly Fix (`F`) updates. CE `2.1.1` / Enterprise `2.1.0` remediate `HCSEC-2026-51` ([Nomad Release Notes](https://developer.hashicorp.com/nomad/docs/release-notes), [HCSEC-2026-51](https://discuss.hashicorp.com/t/hcsec-2026-51-nomad-vulnerable-to-cross-namespace-information-disclosure-in-multiple-endpoints/77929)). |

### Practical Upgrade Implication

Notice the **CE vs. Enterprise backport asymmetry** exposed by `HCSEC-2026-51` (October 29, 2026): Enterprise customers received patches on `2.1.0`, `1.11.12`, and `1.10.18` LTS, whereas **Community Edition (CE) users had to upgrade to `2.1.1`** ([HCSEC-2026-51](https://discuss.hashicorp.com/t/hcsec-2026-51-nomad-vulnerable-to-cross-namespace-information-disclosure-in-multiple-endpoints/77929)). For self-hosted CE fleets, pinning to `1.10.x` LTS does **not** guarantee CE security backports; operators running Nomad CE must track the current `2.x` `V.M.F` line continuously.

---

## 3. Core Architecture & 2025–2026 Feature Evolution

### 3.1 Dynamic Host Volumes & CSI Improvements (`1.10.0`+)

Historically, Nomad operators faced an awkward storage split: static `host_volume` blocks in client HCL (requiring manual directory provisioning and client restarts) vs. full Container Storage Interface (CSI) controller/node plugin stacks. Nomad `1.10.0` bridged this gap with **Dynamic Host Volumes** ([Nomad 1.10 Release Blog](https://www.hashicorp.com/en/blog/nomad-1-10-adds-dynamic-host-volumes-extended-oidc-support-and-more)):

- **Plugin-Driven Local/Networked Provisioning**: Client nodes run lightweight host volume plugins that provision and clean up persistent volumes on demand, with automatic garbage collection controlled by `gc_volumes_on_node_gc`.
- **Enterprise Governance Boundary**: While CE can create and mount dynamic host volumes, **Sentinel policy enforcement** on dynamic host volume specifications, **namespace capacity quotas**, and **namespace/node-pool placement validation** are **Nomad Enterprise** features.
- **CSI Stream & CLI Ergonomics**: Nomad `1.10.0` added CSI volume and plugin lifecycle events to the Nomad event stream, surfaced volume capabilities in `nomad volume status`, and added prefix/wildcard volume deletion.
- **Security Hardening Follow-Through**: Early dynamic host volume deployments surfaced two high-severity flaws in 2026—path traversal in the dynamic host volume plugin directory (`HCSEC-2026-15` / `CVE-2026-7474`, `GH-27919`) and cross-namespace claim deletion (`HCSEC-2026-22`, `GH-28205`)—underscoring that dynamic host volume plugins must run with strict filesystem permissions and up-to-date `2.1.1`+ binaries.

### 3.2 Identity & Auth: OIDC Private Key JWT & PKCE (`1.10.0`+)

Nomad `1.10.0` expanded native OIDC SSO authentication beyond basic client-secret flows ([Nomad 1.10 Release Blog](https://www.hashicorp.com/en/blog/nomad-1-10-adds-dynamic-host-volumes-extended-oidc-support-and-more)):

- **Private Key JWT**: Signed asymmetric client assertions eliminate static shared OIDC client secrets between Nomad servers and identity providers.
- **PKCE (Proof Key for Code Exchange)**: Hardens interactive CLI/UI OIDC authorization code exchanges against authorization code interception.
- **IdP-to-ACL Role Mapping**: Cleanly integrates with self-hosted IdPs such as Keycloak to map OIDC claims directly to Nomad ACL roles, reducing long-lived static management tokens.

### 3.3 Internal Crypto, Go Toolchain & Modularization (`1.10.15`–`1.10.16`, Aug–Sep 2026)

From the upstream [CHANGELOG.md](https://github.com/hashicorp/nomad/blob/main/CHANGELOG.md), late-2026 maintenance releases delivered meaningful internal hygiene:

- **SHA-1 → SHA-256 Migration**: Native Nomad service check IDs (`GH-28361`), Consul check IDs (`GH-28362`), and service rendezvous hashes (`GH-28363`) migrated from SHA-1 to SHA-256, removing legacy cryptographic dependencies that previously complicated FIPS-adjacent compliance reviews.
- **Standalone `jobspec2` Go Module (`GH-28419`)**: Decoupled HCL2 job specification parsing into a standalone Go module, allowing external CI/CD validators, linters, and GitOps controllers to parse Nomad jobspecs without importing the entire Nomad server dependency tree.
- **Runtime & Transport Upgrades**: Updated the Go build toolchain to **Go `1.27.1`**, enabled **HTTP/2** in the Nomad web UI (`GH-28364`), and removed the legacy `-peer-address` Raft peer-removal path (`1.10.1`).

### 3.4 Linux Landlock Sandboxing & Allocation Isolation (`1.10.5`–`1.10.6`)

Nomad's artifact downloader (`go-getter`) and multi-task allocation filesystem layout received defense-in-depth hardening:

- **Landlock Auto-Mitigation (`CVE-2025-8959`, `1.10.5`)**: Nomad clients running on Linux kernels with **Landlock LSM** enabled automatically mitigate `go-getter` sandbox-escape paths; for kernels without Landlock, Nomad added fallback artifact inspection (`GH-26608`) ([CHANGELOG.md](https://github.com/hashicorp/nomad/blob/main/CHANGELOG.md)).
- **Reserved Task Name Guard (`GH-27001`, `1.10.6`)**: Explicitly disallowed tasks named `"alloc"`, which previously collided with the shared allocation directory layout and broke inter-task filesystem isolation.

---

## 4. 2025–2026 Security Advisory Ledger (Multi-Tenant Isolation Audit)

Any team evaluating Nomad for shared or multi-namespace infrastructure should review the 2025–2026 advisory pattern closely:

| Advisory / CVE                          | Date         | Vulnerability Class & Impact                                                                             | Fixed Versions / Mitigation                                  | Source                                                                                                                                                                           |
| --------------------------------------- | ------------ | -------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`HCSEC-2026-51` / `CVE-2026-102260`** | Oct 29, 2026 | Cross-namespace information disclosure across multiple HTTP/API endpoints in multi-namespace clusters    | **CE `2.1.1`**; **Enterprise `2.1.0`, `1.11.12`, `1.10.18`** | [HCSEC-2026-51](https://discuss.hashicorp.com/t/hcsec-2026-51-nomad-vulnerable-to-cross-namespace-information-disclosure-in-multiple-endpoints/77929)                            |
| **`HCSEC-2026-22`**                     | Jul 8, 2026  | Cross-namespace dynamic host volume claim deletion (`GH-28205`)                                          | `1.10.14`+ / `2.x`                                           | [CHANGELOG.md](https://github.com/hashicorp/nomad/blob/main/CHANGELOG.md)                                                                                                        |
| **`HCSEC-2026-19`**                     | Jul 8, 2026  | Docker task driver host namespace bypass on Linux                                                        | Patched in Jul 2026 `1.10.x`/`2.x` wave                      | [CHANGELOG.md](https://github.com/hashicorp/nomad/blob/main/CHANGELOG.md)                                                                                                        |
| **`HCSEC-2026-15` / `CVE-2026-7474`**   | May 12, 2026 | Path traversal in dynamic host volume plugin directory leading to unintended code execution (`GH-27919`) | Patched in May 2026 `1.10.x`/`2.x` wave                      | [CHANGELOG.md](https://github.com/hashicorp/nomad/blob/main/CHANGELOG.md)                                                                                                        |
| **`CVE-2026-6959`**                     | 2026         | Logging FIFO symlink swap attack (`GH-27918`)                                                            | Patched in `1.10.x`/`2.x`                                    | [CHANGELOG.md](https://github.com/hashicorp/nomad/blob/main/CHANGELOG.md)                                                                                                        |
| **`CVE-2025-8959`**                     | 2025         | `go-getter` artifact download sandbox escape (`GH-26608`)                                                | `1.10.5`+; auto-mitigated when Linux **Landlock** is enabled | [CHANGELOG.md](https://github.com/hashicorp/nomad/blob/main/CHANGELOG.md)                                                                                                        |
| **`HCSEC-2025-04` / `CVE-2025-1296`**   | Mar 10, 2025 | Workload identity tokens & client secret tokens leaked unredacted in audit logs (CWE-532, CVSS 6.5)      | `1.9.7`, `1.8.11`, and `1.10.0`+                             | [SentinelOne CVE-2025-1296](https://www.sentinelone.com/vulnerability-database/cve-2025-1296/), [OX Security CVE-2025-1296](https://www.ox.security/ox-radar/cve/CVE-2025-1296/) |
| **`HCSEC-2025-02`**                     | Feb 12, 2025 | Event stream namespace ACL policy bypass via wildcard namespace                                          | Patched in Feb 2025 `1.9.x`/`1.8.x` and `1.10.0`+            | [CHANGELOG.md](https://github.com/hashicorp/nomad/blob/main/CHANGELOG.md)                                                                                                        |

**Architectural Takeaway**: Nomad's namespace ACL boundary is **soft multi-tenancy**, not a hard security perimeter. If untrusted workloads or distinct tenants share a cluster, enforce hardware virtualization boundaries (e.g., microVMs via [Firecracker v1.14–v1.17 & Cloud Hypervisor v51–v55](./firecracker-v114-to-v117-and-cloud-hypervisor-v51-to-v55-2025-2026-rust-vmm-vfio-sev-snp-uffd-snapshots-uaf-cves-and-vs-gvisor-kata-for-fleet-talos-and-homelab-2026.md) or dedicated clusters) rather than relying solely on Nomad namespaces and the Linux Docker driver.

---

## 5. Comparison: Nomad `2.1.1` vs. Talos + Kubernetes 1.38, SUSE RKE2, and IncusOS + LINSTOR

| Dimension                   | HashiCorp Nomad `2.1.1` (CE)                                       | Talos Linux `1.15`/`1.16` + K8s `1.38`                       | SUSE RKE2 (2025–2026)                               | IncusOS + LINSTOR `1.35.x`                       |
| --------------------------- | ------------------------------------------------------------------ | ------------------------------------------------------------ | --------------------------------------------------- | ------------------------------------------------ |
| **License**                 | **BSL 1.1** (source-available; Enterprise gates quotas/Sentinel)   | Apache-2.0 / MPL-2.0 (fully open)                            | Apache-2.0 (fully open)                             | Apache-2.0 + GPLv2/DRBD (fully open)             |
| **Control-Plane Footprint** | Single Go binary (~100–250 MB RAM; embedded Raft)                  | Immutable API-only OS + etcd/apiserver/scheduler             | Single-agent static-pod K8s + FIPS 140-3 crypto     | Immutable OS + Incus daemon + LINSTOR controller |
| **Workload Types**          | Containers, raw/exec binaries, Java, QEMU, Firecracker, batch      | OCI pods, DRA partitionable devices, dynamic containers      | CIS/FIPS hardened OCI pods + Cilium                 | System containers (LXC) + full QEMU/KVM VMs      |
| **Stateful Storage**        | Dynamic Host Volumes (Enterprise quotas) + CSI plugins             | LINSTOR/Piraeus 2.11 CSI, Rook-Ceph, Mayastor                | CSI (Longhorn, LINSTOR, enterprise SANs)            | Native ZFS/LVM + LINSTOR DRBD replication        |
| **Multi-Tenant Governance** | Namespaces + ACLs (soft boundary; Sentinel/quotas Enterprise-only) | RBAC, NetworkPolicies, PodSecurity, ResourceQuotas (all OSS) | CIS-hardened RBAC + Cilium L3/L7 policies (all OSS) | Incus projects + KVM hardware isolation          |
| **Ecosystem Gravity**       | Niche; standalone `jobspec2` module helps custom tooling           | Dominant; CRDs, Operators, GitOps, DRA, OpenBao CSI          | Enterprise/regulated K8s; airgap + FIPS 140-3       | Ideal for VM/homelab hypervisor consolidation    |

Cross-references in this catalog:

- [Kubernetes 1.38 "The Lotus of the Heart" (Dec 2026)](./kubernetes-138-the-lotus-of-the-heart-dec-2026-pod-level-resources-dra-partitionable-devices-was-beta-dynamic-containers-and-30-removed-gates-for-talos-and-fleet-2026.md)
- [Talos Linux 1.15 Hypervisor TPM Lock & Sidero Omni 1.15](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
- [Talos 1.16-alpha & Omni 1.15.2 (Dec 2026)](./talos-116-alpha-and-omni-1152-dec-2026-ghsa-f8w3-image-pull-policy-uki-disk-guids-kvm-isolation-and-fips-revert-2026.md)
- [SUSE RKE2 (2025–2026) FIPS 140-3 & CIS-Hardened Kubernetes vs. Talos & K3s](./suse-rke2-2025-2026-fips-140-3-cis-hardened-kubernetes-static-pods-cilium-airgap-and-vs-talos-linux-and-k3s-for-fleet-and-homelab-2026.md)
- [LINSTOR 1.35.0–1.35.3 & Piraeus Operator 2.11](./linstor-1350-to-1353-and-piraeus-operator-211-shared-lvm-lvmlockd-thick-snapshots-tls-cert-rotation-and-split-brain-hardening-for-talos-and-xostor-2026.md)
- [IncusOS with LINSTOR vs. Talos Linux & XCP-ng for Threadripper Homelab](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md)

---

## 6. Actionable Recommendations for `developing-today/code` (`fleet` & Threadripper Homelab)

1. **Keep `fleet` Primary Orchestration on Talos Linux + Kubernetes 1.38**: Between BSL 1.1 licensing, Enterprise-gated dynamic host volume quotas/Sentinel governance, CE backport asymmetry (`HCSEC-2026-51` requiring CE `2.1.1` while LTS backports went to Enterprise `1.10.18`), and the 2025–2026 multi-namespace CVE cluster, Nomad does not justify splitting `fleet`'s Kubernetes control plane.
2. **Where Nomad Still Fits (Optional Edge / Single-Tenant Batch Pool)**: If a future `fleet` edge node or homelab build-runner pool needs to schedule bare-metal Rust/Zig/Roc binaries or Firecracker microVMs with sub-250 MB orchestrator overhead and zero etcd/K8s API ceremony:
   - Run **Nomad CE `2.1.1`+** (track the IBM `V.M.F` line rather than pinning CE on `1.10.x` LTS).
   - Enable **Linux Landlock** on all Nomad client kernels (`CVE-2025-8959` defense-in-depth).
   - Authenticate operators via **OIDC PKCE / Private Key JWT** backed by a self-hosted IdP instead of static management tokens, and pair secret injection with [OpenBao 2.4–2.7.3](./openbao-24-to-273-2025-2026-declarative-self-init-namespaces-cel-policies-postgres-ha-and-valkey-plugin-2026.md) rather than HashiCorp Vault Enterprise.
   - Treat each Nomad cluster as **single-tenant**; do not rely on Nomad namespace ACLs or the Docker driver to isolate untrusted code.
3. **Standalone `jobspec2` Tooling Opportunity**: If `developing-today/code` ever adopts Nomad for auxiliary batch runners, leverage the newly decoupled `jobspec2` Go module (`GH-28419`) for lightweight CI schema validation without pulling in the full Nomad server graph.

---

## 7. Primary Sources

- [HashiCorp Nomad Release Notes (v1.10–v2.x & IBM V.M.F Lifecycle)](https://developer.hashicorp.com/nomad/docs/release-notes)
- [HashiCorp Nomad v1.10.x Release Notes](https://developer.hashicorp.com/nomad/docs/release-notes/v1-10-x)
- [HashiCorp Blog: Nomad 1.10 adds dynamic host volumes, extended OIDC support, and more](https://www.hashicorp.com/en/blog/nomad-1-10-adds-dynamic-host-volumes-extended-oidc-support-and-more)
- [Nomad Upstream CHANGELOG.md (`GH-28419`, `GH-28361/28362/28363`, `GH-28364`, `GH-28205`, `GH-27919`, `GH-27918`, `GH-27001`, `GH-26608`)](https://github.com/hashicorp/nomad/blob/main/CHANGELOG.md)
- [endoflife.date — HashiCorp Nomad Release & Support Lifecycle](https://endoflife.date/nomad)
- [HCSEC-2026-51: Nomad Vulnerable to Cross-Namespace Information Disclosure in Multiple Endpoints (`CVE-2026-102260`)](https://discuss.hashicorp.com/t/hcsec-2026-51-nomad-vulnerable-to-cross-namespace-information-disclosure-in-multiple-endpoints/77929)
- [SentinelOne Vulnerability Database — CVE-2025-1296 (`HCSEC-2025-04`)](https://www.sentinelone.com/vulnerability-database/cve-2025-1296/)
- [OX Security — CVE-2025-1296 (`HCSEC-2025-04`)](https://www.ox.security/ox-radar/cve/CVE-2025-1296/)
