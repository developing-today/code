# Kubernetes v1.38 Control-Plane Scaling (`KEP-6404`), OCI Seccomp (`KEP-6061`), Webhook Auth (`KEP-6060`), Leader-Election Recovery (`KEP-6361`) & Kubelet `ML-DSA` / `P-384` Certs

- **Catalog Lane:** Databases, AuthZ & Infra (`lane4-b242`)
- **Status:** Living research reference (late-December 2026 Kubernetes v1.38 control-plane & security deep dive)
- **Tracking:** `Refs #20785`
- **Scope:** Late-December 2026 deep dive into the Kubernetes v1.38 (*The Lotus of the Heart*, Dec 16, 2026) control-plane performance and security series: [Scaling API Server Write Throughput by Cutting Allocations](https://kubernetes.io/blog/2026/12/29/kubernetes-v1-38-api-server-write-throughput/) (`KEP-6404`, Dec 29, 2026), [Seccomp profiles from OCI registries (alpha)](https://kubernetes.io/blog/2026/12/22/kubernetes-v1-38-seccomp-profiles-from-oci-registries-alpha/) (`KEP-6061`, Dec 22, 2026), and the v1.38 security/resilience primitives ([Kubernetes v1.38 Release Post](https://kubernetes.io/blog/2026/12/16/kubernetes-v1-38-release/)): admission-webhook authentication (`KEP-6060`), controller-manager leader-election write-gate recovery (`KEP-6361`), and kubelet `ECDSA-P384` / post-quantum `ML-DSA` certificate rotation (`#142046`) for Talos Linux, `fleet`, `launchpad`, and homelab clusters.

## Executive Summary

Following the December 16, 2026 release of Kubernetes v1.38, SIG API Machinery, SIG Scalability, SIG Node, and SIG Auth published deep-dive benchmarks and operational contracts that directly reshape how multi-tenant Talos Kubernetes clusters scale writes and harden control-plane boundaries:

1. **API Server Write Throughput Jumps +60% (`1,800 → 3,000 → 4,800 QPS`) by Cutting Go Allocations (`KEP-6404`):** In large clusters, the bottleneck shifted from etcd reads to `kube-apiserver`'s ~8 GB/s Go GC allocation wall. Across `v1.36` → `v1.37` → `v1.38`, reducing per-write allocations from **4,550 KiB → 2,776 KiB → 1,627 KiB** via `ConsistentGetFromCache` (Beta, on by default) and hot-path allocation cuts scaled healthy sustained Pod status patch throughput from **1,800 QPS → 3,000 QPS → 4,800 QPS (+60% over v1.37)** while streaming **1.39 GB/s** of watch events at **16 ms / 49 ms** (sub-50 ms P99 patch latency), and tripled 5,000-node scale-test Pod footprint from **1.5 GB → 4.5 GB** ([API Server Write Throughput](https://kubernetes.io/blog/2026/12/29/kubernetes-v1-38-api-server-write-throughput/)).
2. **Digest-Pinned Seccomp Profiles via OCI Registries (`KEP-6061`, Alpha) — With Critical Alpha Guardrails:** `SecurityProfileOCI` allows Pods to reference digest-pinned seccomp profiles (`type: OCI`, `oci.ref: ...@sha256:<digest>`) merged strictly downward with the node base profile (never looser). However, **CRI-O v1.38** is the only runtime with shipping support (`cri-o/cri-o#10382`; `containerd` is still in progress in `#14517`/`#13546`), `baseline`/`restricted` Pod Security Standards reject `type: OCI` in alpha, and bypassing the scheduler via `nodeName` onto a `< v1.38` kubelet silently runs containers **`Unconfined`** ([OCI Seccomp Profiles](https://kubernetes.io/blog/2026/12/22/kubernetes-v1-38-seccomp-profiles-from-oci-registries-alpha/)).
3. **Control-Plane Security & Resilience Upgrades (`KEP-6060`, `KEP-6361`, `#142046`):** v1.38 adds automatic short-lived ServiceAccount token authentication from `kube-apiserver` to admission webhooks (`KEP-6060`, Alpha—closing the `CVE-2025-1974` webhook-impersonation class), a transport write-gate for controller-manager leader-election recovery (`KEP-6361`, Alpha—avoiding cold-cache exit storms on transient etcd/API blips), and explicit kubelet `clientCertificateKeyAlgorithm` / `serverCertificateKeyAlgorithm` controls supporting **`ECDSA-P384`** and post-quantum **`ML-DSA`** (`CertificateSigningRequestMLDSA` enabled by default in v1.38) ([Kubernetes v1.38 Release](https://kubernetes.io/blog/2026/12/16/kubernetes-v1-38-release/)).

## Control-Plane & Security Feature Matrix (Kubernetes v1.38)

| Enhancement / KEP | Stage (v1.38) | Verified Mechanism & Benchmarks | Failure Modes / Caveats | Relevance to Talos, `fleet` & `launchpad` |
| :--- | :--- | :--- | :--- | :--- |
| **API Server Write Throughput (`KEP-6404`, `ConsistentGetFromCache`)** | Beta (default on) | Serves consistent reads & conflict retries from watch cache; cuts per-write allocs **4,550 → 2,776 → 1,627 KiB** (`v1.36`→`v1.38`); **4,800 QPS (+60%)**, **1.39 GB/s** watch stream, **16 ms / 49 ms** latency on `c4d-standard-96` (`10,000 × 30 KB` Pods); stabilizes conflict retries at ~15% instead of 5%→100% cliff | Next ceilings move to etcd backend quota (raised 20→32 GiB in perf tests), gzipped cluster-wide lists, and `kube-scheduler` Pod-affinity allocs; whole-object `O(object size)` decode still remains until future subtree-patch extensions | Immediately improves `fleet` / Talos control-plane stability under high-churn agent/controller status patching without extra etcd hardware |
| **OCI Seccomp Profiles (`KEP-6061`, `SecurityProfileOCI`)** | Alpha (opt-in) | Pulls digest-pinned seccomp JSON as OCI artifact; merges with node base profile (restrict-only); kubelet GC via `imageMaximumGCAge` | **Not yet in `containerd`** (CRI-O v1.38 only); rejected by `baseline`/`restricted` PSS; `nodeName` onto `< v1.38` kubelet silently runs `Unconfined`; cached node profiles skip per-Pod registry credential checks | Track `containerd#14517` before enabling on Talos (which runs `containerd`); do not bypass scheduler with `nodeName` |
| **API Server → Webhook Auth (`KEP-6060`)** | Alpha (opt-in) | `kube-apiserver` presents short-lived ServiceAccount token bound to webhook config; verified via `client-go` / `controller-runtime` library | Eliminates manual client-cert rotation and closes network-level webhook impersonation (`CVE-2025-1974` class) | High-value hardening for Kyverno, cert-manager, and custom `fleet` admission webhooks once Beta |
| **Leader-Election Recovery (`KEP-6361`, `LeaderElectionRecovery`)** | Alpha (opt-in) | Transport write-gate blocks mutating verbs (only `GET`/`HEAD`/`OPTIONS`/`TRACE` pass) and cancels in-flight writes on lease loss; process stays up with warm informer caches | Requires controllers to route all mutating clients through the wrapped transport | Prevents cascading cold-cache re-list storms on small 3-node Talos homelab / edge clusters during transient API/etcd blips |
| **Kubelet Cert Algorithms (`#142046`, `CertificateSigningRequestMLDSA`)** | Beta/Default CSR gate | `clientCertificateKeyAlgorithm` & `serverCertificateKeyAlgorithm` support `ECDSA-P256` (default), `ECDSA-P384`, `RSA`, and **`ML-DSA`** (needs TLS 1.3 + compatible clients/signers) | Switching to `ML-DSA` can break external signers, CSR approvers, or TLS proxies that lack ML-DSA support; `ECDSA-P384` is the safe immediate step per Dec 2026 NSA advisory | Align Talos `v1.15`/`v1.16` + cert-manager `v1.22` kubelet rotation to `ECDSA-P384` first, then stage `ML-DSA` after verifying ingress/proxy compatibility |

## Deep Technical Audit

### 1. Why Cutting Allocations Eliminated the API Server Conflict Cliff (`KEP-6404`)

In Kubernetes `v1.36` and `v1.37`, `kube-apiserver` suffered from nonlinear fallback degradation under bursty patch load: once Go allocation rates approached ~8 GB/s, GC mark-assist CPU spiked, slow watchers hit dispatch-budget terminations (triggering full re-lists), and optimistic-concurrency conflict rates jumped from **5% to 100%**, cutting sustained QPS in half ([API Server Write Throughput](https://kubernetes.io/blog/2026/12/29/kubernetes-v1-38-api-server-write-throughput/)).

Two architectural changes in `v1.38` broke that feedback loop:

- **Watch-Cache Reuse (`ConsistentGetFromCache`):** Serving consistent `GET` requests and conflict-retry reads from already-decoded watch-cache objects avoids round-tripping to etcd and re-decoding full 30 KB Pod structs on every write conflict. Under the open-source ClusterLoader2 benchmark (`c4d-standard-96`, `GOGC=100`, 10,000 × 30 KB Pods, 10 continuous Protobuf watchers), conflict rates stayed predictable at **~15%** even as QPS scaled to **4,800 QPS**.
- **Deterministic Allocation Regression Harnesses:** SIG API Machinery paired ClusterLoader2 with a micro-benchmark harness measuring `B/op`, `allocs/op`, wire bytes, and retained heap across **132 JSON, Protobuf, CBOR, and Table scenarios** covering all CRUD/watch verbs, indexed selectors, and CEL admission policies. Future `KEP-6404` extensions aim to eliminate whole-object `O(object size)` decode/re-encode for narrow subtree updates (`status`, `spec.nodeName`) and reduce `managedFields` overhead.

### 2. Cross-Platform, Wasm & Edge/Homelab Implications

- **Talos Linux & `containerd` Constraint:** Because Talos Linux ships `containerd` rather than CRI-O, `KEP-6061` (`SecurityProfileOCI`) cannot be enabled on Talos until `containerd/containerd#14517` lands and Talos adopts that `containerd` release ([OCI Seccomp Profiles](https://kubernetes.io/blog/2026/12/22/kubernetes-v1-38-seccomp-profiles-from-oci-registries-alpha/)).
- **Wasm & Multi-Tenant Agent Workloads:** Pairing `KEP-6404` (higher status-update QPS) with `v1.38`'s `DynamicContainers` (`KEP-5972`) and `KEP-6061` OCI seccomp distribution points toward a cleaner pattern for short-lived sandboxed agent containers on Kubernetes—while Wasm sandboxes (e.g., `wasmtime` / `spin`) still avoid kernel syscall surface and seccomp runtime skew altogether.
- **Post-Quantum Continuity:** Kubernetes v1.38's `ECDSA-P384` / `ML-DSA` kubelet certificate controls align directly with Talos 1.15's P-384/ML-DSA CA roadmap, `cert-manager v1.22`, and `cloudflared 2026.12.2` ML-DSA-44 tunnel hardening.

### 3. Verified Facts vs. Speculation

- **Verified Facts:** All QPS, KiB/write, GB/s, latency (`16 ms / 49 ms`), 5,000-node footprint (`1.5 GB → 4.5 GB`), conflict-rate (`5%→100%` vs `15%`), 132-scenario benchmark, KEP numbers (`#6404`, `#6061`, `#6060`, `#6361`, `#4563`), CRI-O `#10382` vs `containerd` `#14517`/`#13546` runtime status, alpha PSS/`nodeName` limitations, and `#142046` kubelet key-algorithm fields are directly verified from official `kubernetes.io/blog` posts (Dec 16–29, 2026).
- **Open / Unverified:** Exact release target for `containerd` `SecurityProfileOCI` GA support, `KEP-6060` / `KEP-6361` Beta promotion timelines, and `KEP-6404` subtree-patch (`managedFields`) landing dates remain roadmap work.

## Concrete Relevance to `developing-today/code`

1. **Immediate Talos + Kubernetes v1.38 Hardening:** When upgrading `fleet` and homelab Talos clusters to Kubernetes v1.38, leave `ConsistentGetFromCache` at its default-on state, switch kubelet `clientCertificateKeyAlgorithm` and `serverCertificateKeyAlgorithm` to **`ECDSA-P384`** immediately (holding `ML-DSA` until external CSR approvers and proxies are verified), and verify `LimitedSwap` Pod-level memory behavior before rollout.
2. **Webhook Security Roadmap (`KEP-6060`):** Track `KEP-6060` Beta for `fleet` admission webhooks (Kyverno, cert-manager, custom policy engines) to eliminate static webhook mTLS cert management and neutralize `CVE-2025-1974`-class spoofing.
3. **Resilient Small-Cluster Control Planes (`KEP-6361`):** Evaluate `LeaderElectionRecovery` in staging for 3-node Threadripper homelab clusters so brief etcd compactions or network hiccups pause writes via the write-gate instead of triggering controller-manager restarts and watch re-list storms.

## Related Catalog Entries

- [`Kubernetes v1.38` (*The Lotus of the Heart*) Release Overview](./kubernetes-138-the-lotus-of-the-heart-dec-2026-pod-level-resources-dra-partitionable-devices-was-beta-dynamic-containers-and-30-removed-gates-for-talos-and-fleet-2026.md)
- [`etcd v3.6`–`v3.7.5` RangeStream & Talos K8s Hardening](./etcd-v36-to-v375-2025-2026-rangestream-v3store-bootstrap-bbolt-151-dec-2026-security-fixes-and-talos-k8s-137-hardening-2026.md)
- [`Talos 1.16-alpha` & `Omni 1.15.2` Dec 2026 Audit](./talos-116-alpha-and-omni-1152-dec-2026-ghsa-f8w3-image-pull-policy-uki-disk-guids-kvm-isolation-and-fips-revert-2026.md)
- [OCI Runtimes (`runc 1.6.1`, `crun 1.32`, `youki 0.8.0`) Dec 2026 Hardening](./oci-runtimes-runc-161-crun-132-and-youki-080-dec-2026-tmpcopyup-criu-symlink-cves-libpathrs-and-talos-115-kubernetes-hardening-2026.md)
- [`cert-manager v1.18`–`v1.22` P-384 Default & ML-DSA Roadmap](./cert-manager-v118-to-v122-2025-2026-p384-default-ari-mldsa-roadmap-csi-driver-spiffe-and-rfc8813-key-usages-2026.md)
- [`Kyverno 1.14`–`1.20` & External Secrets Operator on Talos](./kyverno-114-to-120-cel-policies-and-external-secrets-operator-10-to-20-with-openbao-gcp-secret-manager-and-cve-2026-130877-on-talos-kubernetes-for-fleet-and-launchpad-2026.md)

## Newly Encountered Queue Candidates

- **Kubernetes v1.38 Per-Pod PID Limits (Dec 23, 2026) & Reporting Node Drain Progress (`EvictionRequest` API, `KEP-4563`, Dec 31, 2026)** ([Kubernetes Blog](https://kubernetes.io/blog/)): Dedicated operational audit for stateful LINSTOR/database drain coordination and per-Pod fork-bomb containment.
- **LINBIT LINSTOR Automatic Replica Rebalancing & DRBD Daisy-Chain Replication** ([LINBIT Software Roadmap](https://linbit.com/software-roadmap/)): Planned background replica-rebalancing heuristics and multi-site WAN daisy-chain relay replication.

## Primary Citations

1. Marek Siarkowicz & Jeffrey Ying (Google), [Kubernetes v1.38: Scaling API Server Write Throughput by Cutting Allocations](https://kubernetes.io/blog/2026/12/29/kubernetes-v1-38-api-server-write-throughput/), Kubernetes Blog (Dec 29, 2026).
2. Sascha Grunert (Red Hat), [Kubernetes v1.38: Seccomp profiles from OCI registries (alpha)](https://kubernetes.io/blog/2026/12/22/kubernetes-v1-38-seccomp-profiles-from-oci-registries-alpha/), Kubernetes Blog (Dec 22, 2026).
3. Kubernetes v1.38 Release Team, [Kubernetes v1.38: The Lotus of the Heart](https://kubernetes.io/blog/2026/12/16/kubernetes-v1-38-release/), Kubernetes Blog (Dec 16, 2026).
4. Kubernetes Blog Index (Dec 2026 series: Per-Pod PID Limits, Node Drain Progress, `kuberc` Stable), [kubernetes.io/blog](https://kubernetes.io/blog/).
5. LINBIT, [Software Roadmap](https://linbit.com/software-roadmap/) & [`LINBIT/linstor-server` Releases](https://github.com/LINBIT/linstor-server/releases).
