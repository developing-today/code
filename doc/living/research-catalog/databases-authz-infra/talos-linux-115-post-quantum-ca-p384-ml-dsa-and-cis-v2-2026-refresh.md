# Talos Linux 1.15 Post-Quantum Cryptography (`P-384`, `ML-DSA`, `X25519MLKEM768`) & CIS Benchmark v2.0.0 (Dec 2026 Refresh)

- **Slug**: `talos-linux-115-post-quantum-ca-p384-ml-dsa-and-cis-v2-2026-refresh`
- **Category**: Immutable Kubernetes OS, Post-Quantum PKI & Compliance Hardening
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Talos 1.15 P-384 / ML-DSA Rotation & CIS v2.0.0 Audit for Homelab Starter](./talos-115-p384-ml-dsa-rotation-and-cis-v2-audit-for-homelab-starter.md)
  - [Talos Linux 1.15 Hypervisor, TPM Lock & Sidero Omni 1.15 (2026)](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
  - [Sidero Omni 1.14–1.15.1: FIPS, etcd CA Rotation, Host Pools & SideroLink PSK (2026)](./sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary (What Changed Since Prior Coverage)

Two late-2026 releases materially sharpen Talos Linux's cryptographic and compliance baseline: (1) Sidero Labs' **Dec 10, 2026** post-quantum architecture update for **Talos Linux 1.15**, which upgrades new `talosctl` CAs from `P-256`/`Ed25519` to **P-384 (`SHA-384`, CNSA 1.0)** across Talos API, Kubernetes, etcd, and aggregator CAs, introduces opt-in **ML-DSA (NIST FIPS 204)** certificates for the Talos API (`--with-pqc`), and adds a **SideroLink pre-shared key** ([Sidero Labs NSA PQC Blog — Dec 10, 2026](https://www.siderolabs.com/blog/nsa-post-quantum-advisory-kubernetes-talos-linux)); and (2) **CIS Talos Linux Benchmark v2.0.0** (released Sep 24, 2026), which maps every control to **NIST SP 800-53 Rev. 5**, expands Trusted Boot (Secure Boot + TPM PCR 7) guidance, and adds rebootless `KmsgLogConfig` kernel log shipping ([Sidero Labs CIS v2.0.0 Blog — Oct 19, 2026](https://www.siderolabs.com/blog/cis-talos-linux-benchmark-v2-0-0-is-out)).

## 2. Talos Linux 1.15 Cryptographic & Post-Quantum Matrix

| Component                                          | Pre-Talos 1.15                                   | Talos 1.15 (New Configs)                                                | Existing Cluster Rotation                                 | PQ / CNSA Posture                                                                               |
| -------------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------- | --------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| **TLS Key Exchange (Talos API & K8s)**             | `X25519 + ML-KEM-768` (default since `1.10`)     | Same                                                                    | Automatic via Go TLS                                      | Hybrid PQ on by default (mitigates HNDL; CNSA 2.0 asks for `ML-KEM-1024`)                       |
| **Talos API CA (`apid`, `trustd`, `talosconfig`)** | `Ed25519`                                        | `P-384` default (`#15211`); opt-in `ML-DSA` via `--with-pqc` (`#15182`) | `talosctl rotate-ca` (`P-384`) or `--with-pqc` (`ML-DSA`) | `ML-DSA-65` in standard `talosctl`; `ML-DSA-87` (CNSA 2.0) only in Talos Enterprise FIPS builds |
| **Kubernetes CA**                                  | `P-256`                                          | `P-384` (`SHA-384`, `#15192`)                                           | `talosctl rotate-ca`                                      | Matches CNSA 1.0 interim floor; not PQ yet                                                      |
| **etcd CA**                                        | `P-256`                                          | `P-384` (`#15192`)                                                      | `talosctl rotate-ca --etcd`                               | Matches CNSA 1.0; not PQ yet                                                                    |
| **Aggregator CA**                                  | `P-256`                                          | `P-384` (`#15192`)                                                      | **Not rotated** by `talosctl rotate-ca`                   | Gap for upgraded clusters requiring full P-384 parity                                           |
| **KubeSpan & SideroLink**                          | KubeSpan PSK (cluster secret); SideroLink no PSK | KubeSpan PSK + **SideroLink PSK** (when server supplies one)            | Automatic when configured                                 | Symmetric-key PQ defense-in-depth layer                                                         |

Source: [NSA Post-Quantum Advisory: Kubernetes on Talos Linux 1.15](https://www.siderolabs.com/blog/nsa-post-quantum-advisory-kubernetes-talos-linux).

## 3. Critical Caveats & Failure Modes

- **ML-DSA Backward Incompatibility**: `--with-pqc` requires `--talos-version` `1.15+`; older Talos nodes cannot parse ML-DSA keys or certificates, so mixed-version clusters must upgrade all nodes before rotating to ML-DSA ([Sidero Labs PQC Blog](https://www.siderolabs.com/blog/nsa-post-quantum-advisory-kubernetes-talos-linux)).
- **FIPS Validation Scope Nuance**: Talos Enterprise Linux FIPS builds rely on the Go Cryptographic Module (**CMVP #5247**, the module vendor's certificate), whose validation covers **ML-KEM** but **not ML-DSA** ([Sidero Labs PQC Blog](https://www.siderolabs.com/blog/nsa-post-quantum-advisory-kubernetes-talos-linux)).
- **Aggregator CA Rotation Gap**: `talosctl rotate-ca` rotates Talos API and Kubernetes CAs by default, and `--etcd` rotates etcd, but the **Aggregator CA is not rotated** by `rotate-ca`—meaning upgraded clusters still carry a `P-256` aggregator CA unless rotated out-of-band ([Sidero Labs PQC Blog](https://www.siderolabs.com/blog/nsa-post-quantum-advisory-kubernetes-talos-linux)).
- **Maintenance Mode Exposure (CIS v2.0.0)**: A node in Talos maintenance mode accepts machine configuration from any network source unless fronted by Omni/SideroLink or strict network isolation ([Sidero Labs CIS v2.0.0 Blog](https://www.siderolabs.com/blog/cis-talos-linux-benchmark-v2-0-0-is-out)).

## 4. CIS Talos Linux Benchmark v2.0.0 Highlights

- **Scope & Mapping**: Supersedes v1.0.0 (July 2024); targets Talos `v1.13` with guidance remaining accurate on `v1.14+`, and maps every recommendation to **NIST SP 800-53 Rev. 5** ([Sidero Labs CIS v2.0.0 Blog](https://www.siderolabs.com/blog/cis-talos-linux-benchmark-v2-0-0-is-out)).
- **Trusted Boot & Live Auditing**: Expands Secure Boot into **Trusted Boot** (Secure Boot + TPM disk encryption with default **PCR 7** binding) auditable via `talosctl get securitystate`. Only **4 controls** remain Manual (software updates, 2 firewall policies, KubeSpan).
- **Rebootless Telemetry**: Recommends `KmsgLogConfig` to enable kernel log shipping without node reboots.

## 5. Project Relevance (`fleet`, `launchpad`, Homelab Threadripper Cluster)

- **Homelab & `fleet` Control Plane**: Standardize new Talos `1.15` configs on `P-384` CAs (matching `doc/2026-11-23T21-26-00Z_decision_p384-root-identity` and `cert-manager` P-384 defaults), enable SideroLink PSK under Omni `1.15+`, and run `talosctl get securitystate` + `KmsgLogConfig` as baseline CIS v2.0.0 checks. Hold off on `--with-pqc` ML-DSA rotation until every node and `talosctl` client in the fleet is pinned at `>= 1.15`.

## 6. Primary Citations

- [NSA Post-Quantum Advisory: Kubernetes on Talos Linux 1.15 — Sidero Labs (Dec 10, 2026)](https://www.siderolabs.com/blog/nsa-post-quantum-advisory-kubernetes-talos-linux)
- [CIS Talos Linux Benchmark v2.0.0 is out — Sidero Labs (Oct 19, 2026)](https://www.siderolabs.com/blog/cis-talos-linux-benchmark-v2-0-0-is-out)
