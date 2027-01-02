# Talos Linux KubeSpan (v1.13–v1.15) & Cilium 1.20 ClusterMesh (KVStoreMesh, Stable MCS-API): WireGuard NAT Traversal, Discovery Cryptography, and Multi-Site Mesh Tradeoffs for `fleet` and Homelab

- **Catalog lane:** Research Library Lane 4 — Databases, AuthZ & Infra (`Refs #20785`)
- **Batch:** `research-library-lane4-b258-v1` (January 2, 2027)
- **Scope:** Architecture, 2025–2026 evolution, cryptographic discovery model, failure modes, and multi-site design tradeoffs between **Talos Linux KubeSpan** (`v1.13`–`v1.15` multi-document `KubeSpanConfig` + Sidero Discovery Service) and **Cilium ClusterMesh** (`v1.18`–`v1.20.6`, mandatory KVStoreMesh, stable MCS-API `v1beta1`, policy isolation), plus Cilium-over-KubeSpan hybrid topologies for `developing-today/code` (`fleet` and homelab Threadripper + cloud clusters).

## 1. Executive Summary

Connecting Kubernetes nodes or clusters across homelab bare metal (behind residential/CGNAT routers) and cloud VPCs (GCP/GKE or bare-metal colocation) forces a sharp architectural choice between **single-cluster stretched WireGuard meshes** and **multi-cluster federated meshes**:

1. **Talos Linux KubeSpan (`v1.13`–`v1.15`)**: Automates a full-mesh WireGuard (UDP `51820`) node-to-node overlay *within one Talos cluster* using an encrypted cluster discovery service (`https://discovery.talos.dev/`). Talos `v1.13`–`v1.15` modernized KubeSpan into standalone multi-document configs (`KubeSpanConfig`, `DiscoveryServiceConfig`, `KubeSpanEndpointsConfig`), added `filters.peerEndpoints` and multi-endpoint discovery support (`v1.14.5`), and formally deprecated the legacy Kubernetes Node-annotation registry after Kubernetes 1.32's `AuthorizeNodeWithSelectors` feature gate broke it ([Talos v1.15 KubeSpan Docs](https://docs.siderolabs.com/talos/v1.15/networking/kubespan); [Talos v1.15 Discovery Service Docs](https://docs.siderolabs.com/talos/v1.15/configure-your-talos-cluster/system-configuration/discovery)).
2. **Cilium ClusterMesh (`v1.18`–`v1.20.6`)**: Connects *multiple independent Kubernetes clusters* into a flat pod-to-pod and service-discovery mesh without stretching a single `etcd` control plane across WAN latency. In 2026, **Cilium 1.20** graduated **MCS-API (`v1beta1`) to stable** in ClusterMesh, made **KVStoreMesh unconditional** whenever `clustermesh-apiserver` is enabled (removing the legacy toggle), and built on Cilium 1.18's `clustermesh.policyDefaultLocalCluster: true` isolation guard ([Cilium 1.20 CNCF Announcement](https://www.cncf.io/blog/2026/09/14/cilium-1-20-gateway-api-externalauth-tcproute-udproute-eni-ipam-for-ipv6-and-more/); [Cilium 1.20.6 ClusterMesh Docs](https://docs.cilium.io/en/stable/network/clustermesh/intro/); [Cilium 1.21 Upgrade Guide](https://docs.cilium.io/en/latest/operations/upgrade/)).

For `developing-today/code`, **KubeSpan** is ideal for small, NAT-traversing single clusters (e.g., homelab nodes + 1–2 cloud ingress workers under 50 peers), whereas **Cilium ClusterMesh** (paired with independent per-site Talos control planes and WireGuard/Cloudflare Tunnel underlay) is strictly superior once homelab and GCP/cloud sites need independent `etcd` failure domains and multi-cluster service failover.

## 2. Talos Linux KubeSpan Architecture & `v1.13`–`v1.15` Evolution

### 2.1 Discovery Service & Zero-Knowledge Encryption Model

KubeSpan relies on Talos's cluster discovery subsystem to exchange WireGuard public keys and reachable node endpoints without manual peer configuration ([Talos v1.15 Discovery Service](https://docs.siderolabs.com/talos/v1.15/configure-your-talos-cluster/system-configuration/discovery)):

- **Client-side encryption before upload:** Affiliate records (including WireGuard public keys) are encrypted with **AES-GCM** using the cluster's shared secret before leaving the node; the discovery server never holds the decryption key.
- **Deterministic endpoint encryption:** Endpoint records are encrypted separately with **AES-ECB** specifically so the discovery server can deduplicate identical endpoints across peers without learning plaintext IPs.
- **Deprecation of Kubernetes registry:** Starting with Kubernetes `1.32`, `AuthorizeNodeWithSelectors` restricts Node resource reads in a way that breaks Node-annotation discovery. Sidero deprecated the Kubernetes registry and disabled it by default—meaning KubeSpan and KubePrism now effectively depend on `DiscoveryServiceConfig` (`https://discovery.talos.dev/` or a commercially licensed self-hosted instance).
- **Commercial governance context:** Following Yardi's acquisition of Sidero Labs on September 14, 2026, Talos Linux remains **MPL-2.0**, while Omni (BSL 1.1) and private self-hosted Discovery Service deployments carry commercial licensing requirements ([On-Prem Kubernetes Ledger 2026](https://www.mrplanb.com/reports/onprem-kubernetes-ledger-2026/talos)).

### 2.2 Multi-Document Configuration (`v1.13`–`v1.15`)

Talos `v1.13`–`v1.15` replaced monolithic networking keys with composable configuration documents ([Talos v1.15 Document Map](https://docs.siderolabs.com/talos/v1.15/reference/configuration/document-map); [Talos v1.14 KubeSpanConfig](https://docs.siderolabs.com/talos/v1.14/reference/configuration/network/kubespanconfig)):

- **`KubeSpanConfig` (`v1.13+`)**: Controls `enabled`, `advertiseKubernetesNetworks` (whether KubeSpan directly routes pod CIDRs vs. letting the CNI encapsulate), `allowDownPeerBypass` (connectivity vs. strict encryption trade-off), `harvestExtraEndpoints` (disabled by default; **do not enable with >50 peers**), `mtu` (default `1420`, calculated as `Underlying MTU - 80`), and three local filters:
  - `filters.endpoints`: Whitelist/blacklist local node IPs advertised as WireGuard endpoints (supports `!CIDR` negation).
  - `filters.excludeAdvertisedNetworks`: Prevent specific subnets from being routed over KubeSpan (must remain reachable via direct L2/L3 routing).
  - `filters.peerEndpoints`: Filter out unreachable private peer endpoints advertised by remote nodes.
- **`KubeSpanEndpointsConfig` (`v1.8+`)**: Announces static/inbound NAT port-forwarded endpoints (`extraAnnouncedEndpoints: ["192.168.101.3:61033"]`).
- **`DiscoveryServiceConfig`**: Mutually exclusive with legacy `.cluster.discovery`; Talos `v1.14.5` added support for configuring multiple discovery service endpoints for resilience.

### 2.3 Operational Caveats & Failure Modes

1. **UDP `51820` HostPort collision:** Kubernetes pods scheduled with `hostPort: 51820` will collide with KubeSpan WireGuard traffic ([Talos v1.15 KubeSpan Docs](https://docs.siderolabs.com/talos/v1.15/networking/kubespan)).
2. **Asymmetric reply routing on public API endpoints:** A control-plane node receiving Kubernetes API packets on a public IP may reply via its KubeSpan address unless terminated behind a load balancer or KubePrism.
3. **Full-mesh $O(N^2)$ scaling & `etcd` WAN fragility:** KubeSpan maintains peer statuses every 30 seconds and cycles endpoints on handshake loss (`unknown` -> `up` / `down`), but stretching a single Kubernetes control plane + `etcd` across WAN links exposes cluster availability to WAN jitter and splits.
4. **Cilium interaction traps:**
   - **Cilium native WireGuard fails across NAT** because it assumes direct node IP reachability, whereas KubeSpan traverses NAT ([Talos Hybrid Cilium Benchmarks](https://dev.to/bnovickovs/comparing-cilium-networking-setups-on-a-talos-hybrid-kubernetes-cluster-3gdk)).
   - **Never double-encrypt:** Do not enable Cilium WireGuard/IPsec simultaneously with KubeSpan.
   - **VXLAN vs. Native Routing over KubeSpan:** Default Cilium VXLAN over KubeSpan works out of the box (with double encapsulation overhead); Cilium native routing over KubeSpan removes VXLAN overhead but requires `advertiseKubernetesNetworks: true` and custom CIDR/AllowedIPs plumbing, and can conflict with Cilium L2 LoadBalancer announcements.

## 3. Cilium 1.18–1.20 ClusterMesh Architecture & 2026 Milestones

Cilium ClusterMesh connects independent clusters via a `clustermesh-apiserver` pod containing three components ([Cilium 1.20.6 ClusterMesh Docs](https://docs.cilium.io/en/stable/network/clustermesh/intro/)):

- **Embedded `etcd`:** Ephemeral (no persistent storage required; rebuilt from `kube-apiserver` on startup) exposing local cluster identities/endpoints over mTLS via LoadBalancer or NodePort.
- **`apiserver`:** Synchronizes local Kubernetes and Cilium state into the embedded `etcd`.
- **`kvstoremesh`:** Pulls remote cluster state into the local cluster so individual Cilium node agents no longer connect directly to every remote cluster's `etcd`.

### Key 2025–2026 Releases

- **Cilium 1.18 (Aug 2025):** Introduced `clustermesh.policyDefaultLocalCluster: true` (opt-in breaking change restricting `CiliumNetworkPolicy` selectors to the local cluster unless explicitly targeting a remote cluster, preventing accidental cross-cluster access on colliding labels), IPv6 underlay encapsulation, and Encrypted Overlay (applying IPsec after VXLAN/Geneve so security identity metadata is encrypted) ([Isovalent Cilium 1.18](https://isovalent.com/blog/post/cilium-1-18/)).
- **Cilium 1.20 (Sep 2026; `1.20.6` Dec 2026):** Graduated **MCS-API (`v1beta1`) to stable** in ClusterMesh for standardized `ServiceExport`/`ServiceImport` multi-cluster service discovery, made **KVStoreMesh unconditionally enabled** (removing the deprecated Helm toggle), and deprecated Cilium mutual authentication in favor of **Ztunnel Transparent Encryption (Beta)** ([Cilium 1.20 CNCF](https://www.cncf.io/blog/2026/09/14/cilium-1-20-gateway-api-externalauth-tcproute-udproute-eni-ipam-for-ipv6-and-more/); [Cilium Upgrade Guide](https://docs.cilium.io/en/latest/operations/upgrade/)).
- **Trust-boundary warning:** Cilium's own ClusterMesh documentation explicitly warns that sanity checks cannot prevent a compromised remote Cilium control plane from injecting malicious state; **only connect mutually trusted clusters with equivalent security postures**.

## 4. Direct Comparison: KubeSpan vs. Cilium ClusterMesh vs. Cilium Native WireGuard

| Dimension | Talos KubeSpan (`v1.13`–`v1.15`) | Cilium 1.20 ClusterMesh | Cilium Native WireGuard |
| :--- | :--- | :--- | :--- |
| **Topology scope** | Single Kubernetes cluster across NAT/WAN | Multiple independent clusters (flat IP space) | Single cluster on direct-routable LAN/VPC |
| **Control-plane blast radius** | Shared `etcd` across sites | Isolated `etcd` per cluster (rebuilt KVStoreMesh) | Shared `etcd` |
| **NAT traversal** | Built-in via Discovery Service + endpoint cycling | Requires underlay connectivity (VPN/Direct/KubeSpan) | Fails behind NAT (needs direct node IPs) |
| **Encryption** | Kernel WireGuard (UDP `51820`, node-to-node) | mTLS control plane + optional IPsec/WireGuard data plane | Kernel WireGuard (pod-to-pod / node-to-node) |
| **Service discovery** | Standard single-cluster Kubernetes Services | Global Services + **stable MCS-API (`v1beta1`)** | Standard single-cluster Kubernetes Services |
| **Scale ceiling** | Small/medium (`harvestExtraEndpoints` <=50 peers) | Large multi-cluster (KVStoreMesh fans out locally) | Large single cluster |
| **External dependency** | `discovery.talos.dev` (or commercial self-hosted) | Self-contained (`clustermesh-apiserver` per cluster) | Self-contained |

## 5. Concrete Recommendations for `fleet` and Homelab

1. **Single-site homelab (Threadripper Talos cluster):** Disable KubeSpan and use **Cilium native WireGuard** (or IPsec encrypted overlay on Cilium 1.18+) on the local VLAN—one source of truth for encryption, no UDP `51820` HostPort conflicts, full Cilium L2/BGP announcement compatibility, and zero dependency on `discovery.talos.dev`.
2. **Stretched small hybrid cluster (<20 nodes, homelab + cloud edge workers):** Enable **Talos KubeSpan** (`KubeSpanConfig` with explicit `filters.endpoints` and `filters.peerEndpoints` excluding unreachable RFC1918 LANs, `allowDownPeerBypass: false`, `harvestExtraEndpoints: false`), keep `etcd` control-plane nodes co-located in one low-latency site, and run Cilium in VXLAN mode *without* Cilium WireGuard encryption.
3. **Multi-site production `fleet` (homelab Talos + GCP/GKE or second region):** Run independent Talos clusters per site connected via **Cilium 1.20 ClusterMesh** with **MCS-API `v1beta1`**, `clustermesh.policyDefaultLocalCluster: true`, and non-overlapping pod/service CIDRs over a site-to-site WireGuard or Cloudflare Tunnel/Magic WAN underlay.
4. **Watch Discovery Service dependency:** Because the Kubernetes registry is deprecated post-K8s 1.32 and self-hosting Sidero's Discovery Service requires a commercial license, any homelab cluster relying on KubeSpan should document its recovery plan if `discovery.talos.dev` is temporarily unreachable (existing handshakes persist until reboot, when a node must re-publish its ephemeral WireGuard key).

## 6. Related Catalog Entries

- [Cilium 1.18–1.20 & Tetragon 1.8 (eBPF Gateway API, ExternalAuth, TCPRoute & Multi-Pool IPAM)](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
- [Bare-Metal Kubernetes Load Balancing (Cilium BGP v2, L2 Announcements, MetalLB, kube-vip & Talos VIP)](./bare-metal-kubernetes-load-balancing-2025-2026-cilium-bgp-v2-l2-announcements-metallb-frr-k8s-kube-vip-and-talos-native-vip-for-fleet-and-homelab-2026.md)
- [CNCF Karmada v1.15–v1.18 (Hybrid Cloud Overflow Scheduling & Stateful Failover vs. Cilium for Talos/GKE)](./cncf-karmada-v115-to-v118-2025-2026-hybrid-cloud-overflow-scheduling-stateful-failover-cve-2024-56513-pull-agent-hardening-and-vs-argo-cd-flux-cilium-for-talos-gke-fleet-2026.md)
- [Cloudflare Tunnel (`cloudflared` 2026.12.2, ML-DSA-44 Post-Quantum & Talos K8s Ingress)](./cloudflare-tunnel-cloudflared-2026-12-2-ml-dsa-44-post-quantum-url-normalization-access-for-infrastructure-and-k8s-talos-ingress-for-fleet-and-homelab-2026.md)
- [Cozystack 1.7–1.8 (Blockstor, LINSTOR, Talm, Talos 1.14 & DRBD/ZFS Gotchas)](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md)
- [GCP GKE 1.35–1.38 Autopilot vs. Talos Linux & Cloud Run for `fleet` and Homelab](./gcp-gke-135-to-138-autopilot-custom-computeclasses-dataplane-v2-image-streaming-and-pricing-2025-2026-vs-talos-linux-and-cloud-run-for-fleet-and-homelab-2026.md)
