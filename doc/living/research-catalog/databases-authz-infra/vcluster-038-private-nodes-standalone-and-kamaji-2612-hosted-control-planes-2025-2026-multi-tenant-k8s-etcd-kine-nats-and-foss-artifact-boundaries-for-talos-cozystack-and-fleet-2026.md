# vCluster (`v0.27`–`v0.38` / Platform `v5.0`) and Clastix Kamaji (`26.12.3-edge`): 2025–2026 Multi-Tenant Hosted Kubernetes Control Planes, Shared `etcd`/`kine`-NATS, and FOSS Artifact Boundaries for Talos, Cozystack, and Fleet

- **Status:** Active Reference (`research-library-lane4`, batch `b150`)
- **Last Verified:** 2026-12-28
- **Related Issues:** `#20785`
- **Sibling References:**
  - [Cozystack 1.7 to 1.8: blockstor-go, LINSTOR, Talm, Talos 1.14, DRBD/ZFS Gotchas, and CNCF Incubation](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md)
  - [Talos Hypervisor GA (Dec 2026): Talos 1.15 ARM64/Cloud-Init Bridge Limitations vs. 1.16 and Talos Director Commercial Boundary](./talos-hypervisor-ga-dec-2026-talos-115-arm64-cloud-init-bridge-limitations-vs-116-and-talos-director-commercial-boundary-2026.md)
  - [etcd v3.6 to v3.7.5: RangeStream, v3store Bootstrap, bbolt 1.5.1, Dec 2026 Security Fixes, and Talos K8s 1.37 Hardening](./etcd-v36-to-v375-2025-2026-rangestream-v3store-bootstrap-bbolt-151-dec-2026-security-fixes-and-talos-k8s-137-hardening-2026.md)
  - [KubeVirt v1.5 to v1.10: Multi-Hypervisor HAL, TDX, CBT, and Talos/LINSTOR Live Migration](./kubevirt-v15-to-v110-2025-2026-multi-hypervisor-hal-tdx-cbt-c-monitor-and-talos-linstor-live-migration-2026.md)
  - [Sidero Omni 1.14 to 1.15.1: FIPS, etcd CA Rotation, Host Pools, and SideroLink PSK](./sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026.md)
  - [Starter: Cozystack v1.6.0 Talos + KubeVirt + LINSTOR Bare-Metal Private Cloud Evaluation](./starter-cozystack-v160-talos-kubevirt-linstor-bare-metal-private-cloud-evaluation-2026.md)

## 1. Executive Summary

Running multi-tenant Kubernetes on bare-metal clusters (such as our Threadripper homelab on Talos Linux + LINSTOR or Fleet's tenant workloads) forces an architectural choice between weak namespace isolation and expensive full-cluster-per-tenant sprawl (where every tenant pays for 3 dedicated control-plane VMs and an independent Raft `etcd` quorum). Two architectures now dominate the Hosted Control Plane (HCP) and virtual-cluster space in 2025–2026:

1. **[vCluster (`v0.27`–`v0.38` & Platform `v4.6`–`v5.0`)](https://www.vcluster.com/blog/vcluster-labs-2026-year-in-review)** (vCluster Labs, formerly Loft Labs) expanded beyond its original "shared-node virtual cluster" model to ship **Private Nodes (`v0.27`)**, **Auto Nodes (`v0.28`, Karpenter integration)**, **vCluster Standalone (`v0.29`, bare-metal/VM hostless bootstrap)**, **vCluster Free & `vind` (`v4.6`, Jan 2026)**, **`vMetal` (`v4.8`, Mar 2026)**, **Stacks (`v4.12` LTS, Oct 2026)**, and **Platform `v5.0` (Nov 2026)**.
2. **[Clastix Kamaji (`26.12.3-edge`, Apache-2.0)](https://github.com/clastix/kamaji/releases)** runs CNCF-conformant tenant control planes (`kube-apiserver`, `kube-controller-manager`, `kube-scheduler`) as pods in a management cluster via `TenantControlPlane` CRDs, consolidating state onto shared prefix-isolated `etcd` or **`kine` backed by PostgreSQL, MySQL, or NATS**—with built-in **Konnectivity** reverse tunnels for NAT/edge worker nodes and Blue/Green zero-mixed-version upgrades.

**Key 2026 Governance / FOSS Finding:** Both projects drew sharper commercial boundaries in 2026 that directly affect Fleet and homelab adoption:
- **Kamaji** moved to CalVer (`26.10.x-edge` through `26.12.3-edge` in Dec 2026) where public GitHub/Docker Hub builds are explicitly labeled `-edge` ("intended for testing and evaluation purposes only"), while **stable release artifacts require a Clastix commercial subscription** ([GitHub Releases](https://github.com/clastix/kamaji/releases)).
- **vCluster** opened Private Nodes, Auto Nodes, embedded `etcd`, and single-node Standalone in **vCluster Free** (Jan 2026), while reserving **HA Standalone control planes (HA `etcd`)**, enterprise multi-region Platform features, and commercial support for paid tiers ([vCluster Standalone blog](https://www.vcluster.com/blog/vcluster-standalone-multi-tenancy-kubernetes)).

## 2. Architecture Comparison: vCluster vs. Kamaji

| Dimension | vCluster (`v0.27`–`v0.38` / Platform `v5.0`) | Clastix Kamaji (`26.12.3-edge`) |
| :--- | :--- | :--- |
| **Core Model** | Full tenancy spectrum: Shared Nodes (host-synced pods), **Private Nodes** (production default; dedicated tenant worker nodes + per-tenant CNI/storage), Auto Nodes (Karpenter), and Standalone (no host cluster) | Pure **Hosted Control Plane (HCP)**: tenant API server, controller manager, and scheduler run as pods in a central management cluster; worker nodes join from anywhere (bare metal, KubeVirt VMs, cloud, edge) |
| **State / Datastore** | Embedded `etcd` (opened in vCluster Free Jan 2026), external `etcd`, or SQLite/SQL via `kine`; HA `etcd` on Standalone requires Enterprise license | Shared `etcd` with per-tenant prefix isolation (no dedicated Raft quorum per tenant) OR **`kine` with PostgreSQL, MySQL, or NATS** |
| **Worker Networking / Edge** | Private Nodes join tenant control plane directly with dedicated CNI and storage; `vMetal` manages underlying bare metal/VMs | Built-in **Konnectivity** reverse tunnels allow worker nodes behind NAT or with non-routable IPs to join cleanly without custom VPN/overlay plumbing |
| **Upgrades & Cert Lifecycle** | Managed via vCluster CLI / Platform templates & Stacks (`v4.12` LTS) | Automated per-tenant PKI cert generation/rotation + **Blue/Green control-plane upgrades** (zero mixed-version serving window) |
| **Local Dev / CI Story** | **`vind`** (vCluster in Docker, 100% open source, Jan 2026) directly replaces `kind` (`vcluster use driver docker`) | Requires an existing management Kubernetes cluster (e.g., `kind`/Talos) running the Kamaji operator |
| **Licensing & Artifact Boundary** | Core vCluster & `vind` open source; vCluster Free includes Private/Auto Nodes & single-node Standalone; HA Standalone & Platform `v5.0` commercial | Apache-2.0 source code; **public container images are CalVer `-edge` builds**; Clastix gates production **stable release artifacts** behind a paid subscription |

## 3. 2025–2026 Evolution & Verification of Claims

### 3.1 vCluster's Shift From Virtual Clusters to Bare-Metal Cloud Stack
- **Verified milestones ([Oct 2025](https://www.vcluster.com/blog/recapping-the-future-of-kubernetes-tenancy-launch-series), [Dec 18, 2026](https://www.vcluster.com/blog/vcluster-labs-2026-year-in-review)):**
  - `v0.27` (Sep 2025): **Private Nodes** eliminated the shared-node noisy-neighbor and kernel-isolation limitations of classic vCluster, enabling dedicated GPUs and per-tenant CNIs.
  - `v0.28` (Sep 2025): **Auto Nodes** integrated Karpenter for elastic worker provisioning across cloud and bare metal.
  - `v0.29` (Oct 1, 2025): **vCluster Standalone** removed the "Cluster 1 problem" by running a self-sufficient control plane directly on bare metal/VMs (default CoreDNS, `kube-proxy`, Flannel; configurable alternative CNIs).
  - **2026 cadence (`v0.31`–`v0.38` paired with Platform `v4.6`–`v5.0`):** `v4.6` (Jan: vCluster Free + `vind`), `v4.8` (Mar: `vMetal` bare-metal/VM API + Certified Stacks), `v4.10` (Jun: VM management + Gateway API), `v4.11` (Jul: Fleet Observability), `v4.12` (Oct: Stacks + first LTS, including open-source NVIDIA Run:ai, Dynamo, Saturn Cloud stacks), and `v5.0` (Nov: Private customer clouds supporting K8s, Slurm, and inference).
- **Vendor claims (unverified independently):** vCluster Labs states it powers 100K+ GPUs and 1M+ CPUs across 50+ GPU clouds, and cites SemiAnalysis ClusterMAX scoring vCluster Private Nodes against 87 of 142 AI-cloud security criteria. Treat these as vendor-reported marketing figures rather than independent benchmarks.

### 3.2 Clastix Kamaji's Hosted Control Plane & Shared Datastore Model
- **Verified facts ([Clastix Kamaji](https://clastix.io/kamaji/), [GitHub Releases](https://github.com/clastix/kamaji/releases)):**
  - Declarative `TenantControlPlane` CRD reconciles API server, controller manager, scheduler, PKI certificates, and kubeconfigs inside a management cluster.
  - Supports consolidating many tenant control planes onto a single shared `etcd` (prefix-isolated) or `kine` (PostgreSQL, MySQL, or NATS), avoiding per-tenant 3-node Raft overhead.
  - As of December 2026, `clastix/kamaji` reached `26.12.3-edge` (108 releases, ~2.1k GitHub stars, GPG-signed commits), explicitly noting on every public release that `-edge` tags are for testing/evaluation and stable binaries are subscription-gated.
- **Vendor claims (unverified independently):** Clastix cites `16 seconds` to provision a running control plane, `10 seconds` per Blue/Green upgrade, and "up to 60% hardware resource saving" vs. dedicated control-plane VMs, plus production deployments at OVHcloud, Rackspace, and NVIDIA.

## 4. Failure Modes & Operational Trade-Offs

1. **Shared-Datastore Blast Radius (Kamaji):** Prefix-isolated shared `etcd` eliminates Raft quorum sprawl, but a single runaway tenant generating massive Watch/List pressure or compaction churn can degrade API latency across all co-hosted tenants unless per-tenant API Priority & Fairness (APF) and quota caps are enforced.
2. **CalVer `-edge` Supply-Chain Risk (Kamaji):** Organizations running self-hosted Kamaji (including Cozystack deployments) without a Clastix subscription must decide whether to pin audited `-edge` tags or build/maintain their own signed release artifacts from Apache-2.0 source—mirroring the commercial-boundary pattern already documented for Talos Director and ClickHouse SharedMergeTree.
3. **Host-Layer Lock-In & HA Gating (vCluster Standalone):** Running vCluster Standalone replaces Talos/kubeadm as the host layer, which simplifies single-vendor ops for commercial buyers but sacrifices Talos Linux's immutable API-driven OS security model—and gates HA `etcd` on Standalone behind an Enterprise license.
4. **Shared-Node vs. Private-Node Isolation:** Classic vCluster Shared Nodes still share host kernels and node-level resources; regulated, untrusted, or GPU workloads require **Private Nodes** (or Kamaji + KubeVirt VMs on Talos/LINSTOR).

## 5. Concrete Relevance to `developing-today/code` (Talos, Cozystack, Fleet, Homelab)

| Target | Recommendation & Trade-Off |
| :--- | :--- |
| **Talos Linux + LINSTOR Threadripper Homelab** | Keep **Talos Linux** as the immutable host OS (do not replace with vCluster Standalone). If spinning up isolated tenant clusters on top of Talos + KubeVirt, **Kamaji** (via Cozystack or standalone operator) fits cleanly—especially with **`kine` over PostgreSQL or NATS** for lightweight non-HA dev tenants—provided we pin and audit Apache-2.0 source builds rather than blindly tracking `:edge`. |
| **Local Dev & CI (`Fleet` / `Launchpad`)** | Evaluate **`vind` (vCluster in Docker, 100% OSS)** as a drop-in replacement for `kind` in CI pipelines that need fast multi-cluster or Gateway API / CRD isolation tests. |
| **Fleet Multi-Tenant Edge / NAT Workers** | Kamaji's built-in **Konnectivity** reverse-tunnel architecture aligns directly with Fleet nodes behind residential/homelab NAT without requiring inbound port forwards; pair with WireGuard/Tailscale/Iroh overlays for defense in depth. |
| **GPU / Multi-Tenant Cloud Scaling** | If Fleet or Launchpad ever hosts isolated customer GPU clusters, **vCluster Private Nodes** (included in vCluster Free) + **Stacks** provides the cleanest path to per-tenant CNI/GPU isolation without giving up Talos as the underlying host cluster. |

## 6. Primary Sources

- [vCluster Labs in 2026: From Bare Metal Up (Dec 18, 2026)](https://www.vcluster.com/blog/vcluster-labs-2026-year-in-review) — 2026 release timeline (`v0.31`–`v0.38`, Platform `v4.6`–`v5.0`, vCluster Free, `vind`, `vMetal`, Stacks).
- [Introducing vCluster Standalone (Oct 1, 2025; Aug 2026 Editor's Note)](https://www.vcluster.com/blog/vcluster-standalone-multi-tenancy-kubernetes) — Tenancy spectrum (Shared Nodes, Private Nodes, Auto Nodes, Standalone) and free vs. Enterprise HA `etcd` boundary.
- [Recapping The Future of Kubernetes Tenancy Launch Series (Oct 25, 2025)](https://www.vcluster.com/blog/recapping-the-future-of-kubernetes-tenancy-launch-series) — `v0.27` Private Nodes, `v0.28` Auto Nodes, `v0.29` Standalone.
- [Releases · `clastix/kamaji` (GitHub)](https://github.com/clastix/kamaji/releases) — CalVer `26.10.x-edge` to `26.12.3-edge` builds and Clastix stable-artifact subscription boundary.
- [Clastix Kamaji Enterprise & Architecture Overview](https://clastix.io/kamaji/) — `TenantControlPlane` CRD, shared `etcd`/`kine` (PostgreSQL/MySQL/NATS), automated PKI, Blue/Green upgrades, Konnectivity reverse tunnels.
