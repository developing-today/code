# Linkerd (`2.18`–`2.20` & `edge-26.12.3`, 2025–2026): Post-Quantum `aws-lc` mTLS, Rate-Limit-Aware EWMA Load Balancing, Native Sidecars, and vs. Cilium `1.20` & Istio Ambient `1.32` on Talos Linux

- **Catalog lane**: Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Tracking issue**: Refs #20785
- **Last verified**: 2026-12-29
- **Primary targets**: `Fleet` / homelab Talos Linux Kubernetes clusters, `Launchpad` service-to-service mTLS/L7 routing, and `id` backend observability

## 1. Executive Summary

**Linkerd** (CNCF Graduated, Rust `linkerd2-proxy` microproxy) shipped three major milestone releases across 2025–2026—**`2.18`** (Apr 23, 2025, `edge-25.4.4`), **`2.19`** (Oct 31, 2025, `edge-25.10.7`), and **`2.20`** (Jun 23, 2026, `edge-26.6.3`)—continuing weekly open-source edge builds through **`edge-26.12.3`** in December 2026 ([Linkerd Releases](https://linkerd.io/releases/)).

Two technical milestones make Linkerd `2.19`–`2.20` stand out in late 2026:

1. **Default Post-Quantum mTLS (`2.19`)**: Linkerd migrated `linkerd2-proxy`'s cryptographic provider from `ring` to **`aws-lc`**, enabling **AES-256-GCM** and hybrid post-quantum **`X25519MLKEM768` (`ML-KEM-768`)** key exchange by default across all meshed pods, with cipher/KEX visibility exported via the `rustls_info` metric ([Announcing Linkerd 2.19](https://linkerd.io/2025/10/31/announcing-linkerd-2.19/), [Sep 2025 Edge Roundup](https://linkerd.io/2025/09/05/linkerd-edge-release-roundup/)).
2. **Rate-Limit-Aware EWMA Load Balancing, Control-Plane Memory Cuts & Default Native Sidecars (`2.20`)**: Linkerd `2.20` extended its EWMA latency-aware load balancer and circuit breaker to react to **HTTP `429`** and **gRPC `RESOURCE_EXHAUSTED`** responses, refactored the destination controller to cut control-plane memory usage by up to **~85%** on high-churn clusters (vendor benchmark claim), brought inbound HTTP/gRPC metrics to parity with outbound metrics with OpenTelemetry semantic conventions, promoted Kubernetes **native sidecar containers** to stable/default, and added **Kubernetes `1.35`** and **Gateway API `1.5.1`** support ([Announcing Linkerd 2.20](https://linkerd.io/2026/06/23/announcing-linkerd-2.20/)).

**Critical governance & packaging caveat**: Since February 2024—and unchanged in late 2026—the open-source Linkerd project **no longer publishes free `stable` release artifacts** ([Linkerd Releases](https://linkerd.io/releases/)). Open-source users run weekly **`edge-YY.M.N`** releases directly (Apache-2.0) or build from `version-2.20` source tags, while pre-built `stable` artifacts (`Buoyant Enterprise for Linkerd 2.19/2.20`, FIPS 140-3, Windows mesh) require a commercial license for organizations with 50+ employees ([CloudOptimo Aug 2026](https://www.cloudoptimo.com/blog/istio-vs-linkerd-vs-cilium-do-you-need-a-service-mesh/)).

## 2. Release Timeline & Architectural Changes (2025–2026)

| Release            | Date         | Corresponding Edge     | Headline Changes                                                                                                                                                                                                                                                                                         |
| ------------------ | ------------ | ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Linkerd `2.18`** | Apr 23, 2025 | `edge-25.4.4`          | Preliminary Windows support, operational hardening, multi-cluster reliability                                                                                                                                                                                                                            |
| **Edge `25.8.x`**  | Aug 2025     | `edge-25.8.1`–`25.8.5` | Default routing switched from `iptables-legacy` to **`iptables-nft`** (`25.8.2`); `policy-controller` merged into main controller image (`25.8.3`); 32-bit ARMv7 dropped (`25.8.1`); `X25519MLKEM768` preferred (`25.8.4`)                                                                               |
| **Linkerd `2.19`** | Oct 31, 2025 | `edge-25.10.7`         | `ring` → **`aws-lc`** migration; default **AES-256-GCM + `ML-KEM-768`** post-quantum mTLS; native sidecars promoted to Beta; blocks traffic to undeclared `ClusterIP` Service ports                                                                                                                      |
| **Linkerd `2.20`** | Jun 23, 2026 | `edge-26.6.3`          | **Rate-limit-aware EWMA LB & circuit breaking** (HTTP `429` / gRPC `RESOURCE_EXHAUSTED`); destination controller refactor (~85% memory cut in vendor high-churn tests); inbound HTTP/gRPC OpenTelemetry metrics parity; native sidecars promoted to **stable/default**; K8s `1.35` & Gateway API `1.5.1` |
| **Edge `26.12.3`** | Dec 2026     | `edge-26.12.3`         | Latest open-source weekly edge release; followed Nov 10, 2026 independent threat model review ([Linkerd Blog](https://linkerd.io/blog/))                                                                                                                                                                 |

## 3. Architecture Comparison: Linkerd `2.20` vs. Istio Ambient `1.32` vs. Cilium `1.20` on Talos Linux

| Dimension                     | Linkerd `2.20` (`edge-26.12.3`)                                                                          | Istio Ambient `1.32`                                                                  | Cilium `1.20` + Tetragon `1.8`                                                           |
| ----------------------------- | -------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| **Data-plane topology**       | **1 tier**: per-pod Rust `linkerd2-proxy` native sidecar (L4 + L7)                                       | **2 tiers**: per-node Rust `ztunnel` (L4 HBONE) + per-namespace Envoy `waypoint` (L7) | **Kernel eBPF CNI** + WireGuard/IPsec (L4) + per-node Envoy for Gateway API / L7         |
| **L7 request hops**           | `proxy → proxy` (2 hops; config change only)                                                             | `ztunnel → waypoint → ztunnel` (3 hops; topology change per namespace)                | eBPF direct (L4); Envoy proxy only on L7 policies/routes                                 |
| **Memory overhead**           | Linear with pod count (~10–20 MB RSS/pod; native sidecars clean up on Job exit)                          | ~80–90% lower memory than Envoy sidecars at high pod density (vendor claim)           | Lowest L4 overhead (shared kernel eBPF + WireGuard)                                      |
| **Post-quantum mTLS**         | **Default** (`aws-lc` `X25519MLKEM768` + AES-256-GCM since `2.19`)                                       | Rust `ztunnel` TLS/FIPS 140-3; SPIFFE/SPIRE trust domains                             | Kernel WireGuard (node-to-node) + optional SPIRE/mutual auth                             |
| **Talos Linux compatibility** | Good (`iptables-nft` default since `edge-25.8.2`; Linkerd CNI plugin avoids `NET_ADMIN` init containers) | Good (requires `istio-cni` ambient mode compatible with Talos read-only `/usr`)       | **Native first-class CNI** on Talos (`kube-proxy` replacement, BGP v2, L2 announcements) |
| **Open-source release model** | Weekly OSS `edge` releases only; `stable` builds commercial via Buoyant (50+ orgs)                       | Full OSS `stable` releases (Apache-2.0, CNCF Graduated)                               | Full OSS `stable` releases (Apache-2.0, CNCF Graduated)                                  |

## 4. Operational Trade-Offs & Failure Modes

- **One-tier simplicity vs. per-pod memory scaling**: Buoyant's June 2026 architectural comparison ([Buoyant Jun 2026](https://buoyant.io/articles/linkerd-vs-istio-ambient-mode-an-operators-architecture-comparison-for-2026/)) highlights a real operational divide: Linkerd runs one Rust proxy type with a single upgrade skew matrix, whereas Istio Ambient requires coordinating `istiod`, per-node `ztunnel` DaemonSet rolls (shared blast radius across all pods on a node), and per-namespace Envoy `waypoint` deployments. Conversely, on dense clusters with thousands of tiny idle pods, Linkerd's per-pod sidecar memory scales linearly with pod count.
- **Native sidecars solve the `Job` trap**: Prior to Kubernetes native sidecars (promoted to default in Linkerd `2.20`), sidecar proxies kept batch `Job` pods alive indefinitely after the main container exited. Native sidecars delegate proxy startup/shutdown ordering directly to `kubelet`.
- **Talos Linux `iptables-nft` & CNI**: Switching default routing to `iptables-nft` (`edge-25.8.2`) removes a historical friction point on modern nftables-only Linux kernels like Talos Linux. For strict Pod Security Admission (`restricted`) namespaces on Talos, deploy the **`linkerd2-cni`** DaemonSet so workloads do not need `NET_ADMIN` in `proxy-init` containers.
- **Open-source `edge` cadence risk**: Running free OSS Linkerd in production means pinning and testing specific `edge-YY.M.N` tags (e.g., `edge-26.6.3` for `2.20` parity, or `edge-26.12.3`) in GitOps (Flux/Argo CD) rather than relying on a separate LTS branch.

## 5. Concrete Relevance & Recommendations for `developing-today/code` (`Fleet`, Talos, `Launchpad`)

1. **Keep Cilium `1.20` as the default Talos CNI + L4/Gateway foundation**: Because `Fleet` and homelab Talos clusters already benefit from Cilium's kernel eBPF datapath, WireGuard encryption, BGP/L2 load balancing, and Tetragon runtime security, adding a second full service mesh purely for L4 encryption is unnecessary overhead.
2. **Where Linkerd `2.20` (`edge-26.12.3`) wins over Cilium/Istio for `Fleet` / `Launchpad`**:
   - **gRPC & HTTP/2 L7 load balancing with `429`/`RESOURCE_EXHAUSTED` awareness**: Kubernetes `ClusterIP` and L4 eBPF do not load-balance long-lived HTTP/2 or gRPC streams per request, nor do they steer around rate-limited replicas. Linkerd `2.20`'s rate-limit-aware EWMA load balancer handles gRPC fan-out and backpressure automatically without deploying per-namespace Envoy waypoints.
   - **Zero-config post-quantum pod-to-pod mTLS (`X25519MLKEM768`)**: If a `Fleet` cluster requires pod-identity SPIFFE mTLS with ML-KEM-768 and automatic Golden Signals / OpenTelemetry inbound+outbound metrics with minimal YAML, pinning Linkerd `edge-26.12.3` (with `linkerd2-cni` + `cert-manager` / `csi-driver-spiffe` trust anchor) is far simpler to operate than Istio Ambient's 3-tier control/ztunnel/waypoint stack.
3. **Avoid mixing Linkerd + Istio Ambient**: Pick either Cilium-only (simplest), Cilium CNI + Linkerd `2.20` (for gRPC L7 EWMA + PQ mTLS without Envoy), or Cilium CNI + Envoy Gateway / Istio Ambient (when full Envoy filter/AI-Gateway extensibility is required).

## 6. Related Catalog Articles

- [Istio Ambient Mesh (`1.30`–`1.32.2`, 2025–2026): Rust `ztunnel`, Weighted Waypoint Canaries, `agentgateway`, Trust-Domain AuthZ, and FIPS 140-3](./istio-ambient-mesh-130-to-132-2-2025-2026-rust-ztunnel-weighted-waypoint-canaries-agentgateway-trust-domain-authz-and-fips-140-3-2026.md)
- [Istio Ambient `1.32` `ztunnel` and `agentgateway` vs. Cilium `1.20` Gateway API and SPIRE on Talos](./istio-ambient-132-ztunnel-and-agentgateway-vs-cilium-120-gateway-api-and-spire-on-talos-2026.md)
- [Cilium (`1.18`–`1.20`) and Tetragon (`1.8`, 2025–2026): eBPF Gateway API, ExternalAuth, TCPRoute, Multi-Pool IPAM, and Stateful Runtime Policies](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
- [Cilium `1.20` Gateway API and Tetragon `1.8` on Talos Homelab](./cilium-120-gateway-api-and-tetragon-18-on-talos-homelab.md)
- [`cert-manager` (`v1.22`) and `csi-driver-spiffe` vs. SPIRE on Talos Kubernetes for `Fleet` and `Launchpad`](./cert-manager-v122-and-csi-driver-spiffe-vs-spire-on-talos-kubernetes-for-fleet-and-launchpad-2026.md)
- [Envoy Gateway (`1.6`–`1.9.1`) and AI Gateway (2025–2026) vs. Cilium and Istio on Talos](./envoy-gateway-16-to-191-and-ai-gateway-2025-2026-cve-2026-47775-sds-timeout-ext-authz-and-policy-merging-vs-cilium-and-istio-on-talos-2026.md)
- [Cloudflare Pingora (`0.6`–`0.9.1`, 2025–2026): Rust Proxy vs. Envoy, Cilium, and Traefik for `Fleet` and `Launchpad`](./cloudflare-pingora-06-to-091-2025-2026-rust-proxy-cve-2026-2833-105299-tokio-154-and-vs-envoy-cilium-traefik-for-fleet-and-launchpad-2026.md)

## 7. Primary Sources

- Linkerd Releases & Versions (`2.18`, `2.19`, `2.20`, `edge-26.12.3`, stable-artifact policy) — [linkerd.io/releases/](https://linkerd.io/releases/)
- William Morgan (Jun 23, 2026) — [Announcing Linkerd 2.20: Rate-limit-aware load balancing, reduced memory usage, better inbound metrics](https://linkerd.io/2026/06/23/announcing-linkerd-2.20/)
- William Morgan (Oct 31, 2025) — [Announcing Linkerd 2.19: Post-quantum cryptography](https://linkerd.io/2025/10/31/announcing-linkerd-2.19/)
- Flynn (Sep 5, 2025) — [Linkerd Edge Release Roundup: September 2025 (`iptables-nft`, `X25519MLKEM768`, `rustls_info`)](https://linkerd.io/2025/09/05/linkerd-edge-release-roundup/)
- Linkerd Blog (Nov 10, 2026 threat model & release index) — [linkerd.io/blog/](https://linkerd.io/blog/)
- Buoyant (Jun 10, 2026) — [Linkerd vs. Istio Ambient Mode: An Operator's Architecture Comparison for 2026](https://buoyant.io/articles/linkerd-vs-istio-ambient-mode-an-operators-architecture-comparison-for-2026/)
- CloudOptimo (Aug 11, 2026) — [Istio vs. Linkerd vs. Cilium: Do You Need a Service Mesh?](https://www.cloudoptimo.com/blog/istio-vs-linkerd-vs-cilium-do-you-need-a-service-mesh/)
