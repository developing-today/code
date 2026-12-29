# Bare-Metal Kubernetes Load Balancing (2025–2026): Cilium BGP Control Plane v2 (`1.20`), MetalLB `0.16` (`FRR-K8s`), Kube-VIP, and Talos Native VIP/BGP for `fleet` and Homelab

- **Category:** Databases, AuthZ & Infra (Kubernetes Networking, Bare-Metal Ingress & Talos Linux)
- **Status:** Living Research Entry — Last verified December 28, 2026
- **Primary Issue Reference:** `Refs #20785`
- **Relevant Targets in `developing-today/code`:** `fleet` bare-metal Talos clusters, Threadripper homelab, Cloudflare Tunnel + Gateway API ingress

## Executive Summary

Bare-metal Kubernetes clusters lack a cloud provider's `LoadBalancer` control plane, forcing operators to combine two distinct layers: (1) **control-plane API VIP availability** and (2) **Service `type: LoadBalancer` IP allocation and advertisement** (via L2 ARP/NDP or BGP ECMP). Through 2025–2026, four major shifts reshaped bare-metal load balancing on immutable **Talos Linux** clusters:

1. **Cilium `1.18–1.20.6` BGP Control Plane v2** consolidated around four declarative CRDs (`CiliumBGPClusterConfig`, `CiliumBGPPeerConfig`, `CiliumBGPAdvertisement`, `CiliumBGPNodeConfigOverride`), added overlapping advertisement selector merging (e.g., community unions), `DefaultGateway` peer auto-discovery, and `ip-pool` Router ID allocation—allowing Cilium-based Talos clusters to eliminate a separate LoadBalancer DaemonSet entirely ([Cilium 1.20.6 Docs](https://docs.cilium.io/en/stable/network/bgp-control-plane/bgp-control-plane/)).
2. **MetalLB `0.16.0–0.16.2` (May–November 2026)** promoted **`FRR-K8s` (`v0.0.25`)** to its default BGP backend (deprecating legacy in-pod FRR mode), enabled `ServiceSelector` filtering on advertisements and per-peer `localASN` overrides, replaced `kube-rbac-proxy` with native TLS/RBAC, and shipped distroless speaker/controller images ([MetalLB Release Notes](https://metallb.universe.tf/release-notes/), [GitHub Releases](https://github.com/metallb/metallb/releases)).
3. **Talos Linux `v1.14+` Native BGP + VRF Workload Peering** introduced a built-in OS-level BGP fabric that can peer locally with **MetalLB (`FRR-K8s`)** or **Cilium BGP** over a VRF-bound `veth` interface using IPv6 transport + `capability extended-nexthop`, selectively importing Service VIPs into Talos's fabric routing table ([Talos MetalLB BGP Docs](https://docs.siderolabs.com/talos/v1.14/networking/bgp/metallb)).
4. **Talos Native VIP vs. Kube-VIP:** For Kubernetes API server HA on L2 subnets, Talos's declarative native VIP (`controlplane.yaml`) avoids extra Kubernetes manifests and Pod Security exceptions, while **Kube-VIP** remains useful mainly when per-service L2 leader election is desired without Cilium L2 or MetalLB ([Talos Proxmox Guide](https://blog.tazlab.net/guides/talos-proxmox-complete-guide/)).

For `developing-today/code`'s Talos homelab and `fleet` clusters (already running Cilium `1.20` and Cloudflare Tunnel), the cleanest zero-extra-component stack is **Talos Native VIP for the API server + Cilium `1.20` BGP Control Plane v2 (or Cilium L2 where no BGP router exists) for internal `Gateway` / `LoadBalancer` VIPs**, reserving **MetalLB `0.16` (`FRR-K8s`)** for multi-actor FRR topologies or clusters requiring advanced FRR route policies.

## 1. Comparative Architecture Matrix (Late 2026)

| Capability                              | Cilium `1.20` BGP Control Plane v2                                            | MetalLB `0.16.2` (`FRR-K8s` Default)                                          | Kube-VIP                                              | Talos Native VIP / Native BGP (`v1.14+`)                            |
| :-------------------------------------- | :---------------------------------------------------------------------------- | :---------------------------------------------------------------------------- | :---------------------------------------------------- | :------------------------------------------------------------------ |
| **Control-Plane API VIP**               | No (workload/Service VIPs only)                                               | No (workload/Service VIPs only)                                               | Yes (static pod / DaemonSet)                          | **Yes** — declarative L2 VIP in `controlplane.yaml`                 |
| **Service `LoadBalancer` L2 (ARP/NDP)** | Yes (Cilium L2 Announcements)                                                 | Yes (`L2Advertisement` + memberlist)                                          | Yes (supports per-service leader election)            | No (OS-level routing/VIP, not K8s `Service` IPAM)                   |
| **Service `LoadBalancer` BGP / ECMP**   | **Yes** (`CiliumBGPClusterConfig` + `CiliumBGPAdvertisement`, `/32` & `/128`) | **Yes** (`FRR-K8s` default, `BGPPeer`, `FRRConfiguration`, extended next-hop) | Yes (basic BGP mode)                                  | **Fabric BGP** (peers with Cilium BGP or MetalLB `FRR-K8s` via VRF) |
| **Extra DaemonSet / Attack Surface**    | Zero (runs inside existing Cilium agent)                                      | Controller + Speaker + `frr-k8s` (distroless, native TLS/RBAC in `0.16+`)     | Additional privileged DaemonSet/static pod            | Zero (built into Talos OS)                                          |
| **Multi-Actor FRR Sharing**             | No                                                                            | **Yes** (`FRR-K8s` merges non-conflicting `FRRConfiguration` CRDs)            | No                                                    | Peers with local workload speakers over `veth-workload`             |
| **Best Fit**                            | Cilium-native Talos clusters (homelab & `fleet`)                              | Complex BGP fabrics, multi-tenant FRR, or non-Cilium CNIs                     | Non-Talos clusters needing unified API+Service L2 VIP | Talos API HA (VIP) and OS-level ToR BGP fabric integration          |

## 2. Deep Dive: Cilium `1.20` BGP Control Plane v2

Enabled via `bgpControlPlane.enabled=true` in Helm (`cilium/cilium --version 1.20.6`), Cilium's BGP Control Plane v2 cleanly separates topology, peering, prefix selection, and per-node overrides across four CRDs ([Cilium 1.20.6 BGP Configuration](https://docs.cilium.io/en/stable/network/bgp-control-plane/bgp-control-plane-configuration/)):

- **`CiliumBGPClusterConfig`:** Selects nodes via `nodeSelector` and defines named BGP instances and peers. Supports `autoDiscovery` (`DefaultGateway` mode) to automatically peer with each node's default gateway without hardcoding per-rack ToR IPs.
- **`CiliumBGPPeerConfig`:** Reusable peering template (timers, graceful restart, auth, EBGP multihop, address families) shared across multiple peers.
- **`CiliumBGPAdvertisement`:** Selects prefixes (`Service` VIPs as exact `/32` or `/128` routes, PodCIDRs) and attaches BGP attributes (`LocalPreference` for iBGP—ignored on eBGP—and communities). Starting in **Cilium `1.18+`**, overlapping `CiliumBGPAdvertisement` selectors matching the same Service are explicitly supported (e.g., communities take the union across all matching advertisements) rather than last-match-wins.
- **`CiliumBGPNodeConfigOverride`:** Per-node overrides (such as `routerID` or `localPort`) matched by node name, instance name, and peer name.

### Operational Caveats

- **Address-Family Coupling:** Cilium BGP Control Plane can only advertise routes for the address family configured on the Cilium Agent (you cannot advertise IPv4 VIPs on an IPv6-only Cilium cluster, or vice versa).
- **Control Plane Only:** Cilium's BGP Control Plane does **not** program the Linux/eBPF datapath—do not rely on it to establish intra-cluster pod reachability; that remains the responsibility of Cilium's eBPF kube-proxy replacement and Gateway API dataplane (see [`./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md`](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)).
- **Router ID Allocation:** In `bgpControlPlane.routerIDAllocation.mode=default`, Cilium uses the node's IPv4 address (or the lower 32 bits of the `cilium_host` MAC on IPv6 single-stack). For IPv6-only clusters where MAC collisions or readability matter, switch to `mode=ip-pool` with a dedicated IPv4 CIDR (e.g., `10.0.0.0/24`).

## 3. Deep Dive: MetalLB `0.16` (`FRR-K8s`) & Talos Native BGP Integration

MetalLB `0.16.0` (May 20, 2026) through `0.16.2` (November 4, 2026) completed the architectural migration to **`FRR-K8s`** (`v0.0.25`) as the default BGP engine, deprecating the legacy in-pod FRR backend ([MetalLB Release Notes](https://metallb.universe.tf/release-notes/), [GitHub Releases](https://github.com/metallb/metallb/releases)):

- **Shared FRR Daemon (`FRR-K8s`):** Instead of MetalLB owning a private FRR instance inside its speaker pod, `FRR-K8s` runs a shared FRR control plane that merges non-conflicting `FRRConfiguration` CRDs from MetalLB and other cluster actors (such as CNI or host routing controllers).
- **`0.16` Feature & Security Upgrades:** Per-peer `localASN` overrides (`local-as <ASN> no-prepend replace-as`), `ServiceSelector` on advertisement CRs (allowing selective advertisement of a subset of Services within an `IPAddressPool`), configurable memberlist parameters via env vars, distroless speaker/controller images, and removal of `kube-rbac-proxy` in favor of native HTTPS metrics with TLS/RBAC.
- **Talos `v1.14+` Native BGP Peering Pattern:** On Talos Linux, [Sidero's official MetalLB BGP guide](https://docs.siderolabs.com/talos/v1.14/networking/bgp/metallb) disables MetalLB's in-pod FRR (`frrk8s.enabled=true`, `speaker.frr.enabled=false`) and peers MetalLB's `BGPPeer` (`dualStackAddressFamily: true`) locally over a `veth-workload` link into Talos's VRF-bound `workload` BGP instance, attaching an `FRRConfiguration` with `capability extended-nexthop` so IPv4 Service VIPs traverse an IPv6 link-local/ULA session before Talos imports and exports them to the physical fabric.

## 4. Failure Modes & Design Trade-Offs

1. **L2 Single-Node Bottleneck & Failover Lag:** Both MetalLB L2 and Cilium L2 elect a single node to answer ARP/NDP for a given VIP. All ingress traffic for that VIP enters through one NIC before kube-proxy/eBPF forwards it east-west, and node failure incurs gratuitous-ARP/lease failover latency. Use BGP ECMP whenever an upstream router (OPNsense/FRR, UniFi/VyOS, MikroTik, or ToR switch) supports BGP.
2. **Pod Security Admission (PSA) Friction on Talos:** MetalLB speakers and Kube-VIP require `hostNetwork: true` and `NET_RAW`/`NET_ADMIN` capabilities in their namespace, requiring privileged PSA labels on `metallb-system` or `kube-system`. Using **Talos Native VIP + Cilium BGP Control Plane v2** avoids granting privileged PSA exemptions to any additional namespace beyond Cilium itself.
3. **`externalTrafficPolicy: Local` vs. `Cluster`:** With BGP ECMP, `externalTrafficPolicy: Local` preserves client source IPs and avoids extra east-west hops, but **only nodes hosting a ready endpoint pod advertise the `/32` VIP**. If your Gateway controller (Cilium Gateway API, Envoy Gateway, or Traefik) runs as a Deployment with fewer replicas than nodes, confirm BGP withdrawal/re-advertisement convergence matches your health-check budget.
4. **Public vs. Private Ingress Split:** On homelab and `fleet` clusters behind Cloudflare, prefer **Cloudflare Tunnel (`cloudflared`)** for public internet ingress (avoiding residential ISP BGP/static-IP dependencies and port forwarding; see [`./cloudflare-tunnel-cloudflared-2026-12-2-ml-dsa-44-post-quantum-url-normalization-access-for-infrastructure-and-k8s-talos-ingress-for-fleet-and-homelab-2026.md`](./cloudflare-tunnel-cloudflared-2026-12-2-ml-dsa-44-post-quantum-url-normalization-access-for-infrastructure-and-k8s-talos-ingress-for-fleet-and-homelab-2026.md)), while using **Cilium BGP/L2** strictly for LAN/VPN/homelab internal `Gateway` VIPs.

## 5. Concrete Recommendations for `developing-today/code`

- **Threadripper Talos Homelab (`talos-linux-115` + Cilium `1.20`):**
  1. Keep **Talos Native VIP** in `controlplane.yaml` for Kubernetes API HA (zero extra manifests; see [`./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md`](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)).
  2. Enable **Cilium `1.20` BGP Control Plane v2** (`bgpControlPlane.enabled=true`) peered to the homelab router for internal Gateway API VIPs (Cilium Gateway, Envoy Gateway, or Traefik; see [`./cilium-120-gateway-api-and-tetragon-18-on-talos-homelab.md`](./cilium-120-gateway-api-and-tetragon-18-on-talos-homelab.md), [`./envoy-gateway-16-to-191-and-ai-gateway-2025-2026-cve-2026-47775-sds-timeout-ext-authz-and-policy-merging-vs-cilium-and-istio-on-talos-2026.md`](./envoy-gateway-16-to-191-and-ai-gateway-2025-2026-cve-2026-47775-sds-timeout-ext-authz-and-policy-merging-vs-cilium-and-istio-on-talos-2026.md), and [`./traefik-v35-to-v37-gateway-api-2025-2026-ingress-nginx-migration-pq-tls-cve-2026-54765-and-71324-vs-envoy-gateway-19-and-cilium-120-on-talos-2026.md`](./traefik-v35-to-v37-gateway-api-2025-2026-ingress-nginx-migration-pq-tls-cve-2026-54765-and-71324-vs-envoy-gateway-19-and-cilium-120-on-talos-2026.md)). Fall back to Cilium L2 Announcements only on flat switches without BGP.
  3. Do **not** install Kube-VIP alongside Talos Native VIP + Cilium, and reserve **MetalLB `0.16` (`FRR-K8s`) + Talos Native BGP** for multi-rack `fleet` deployments requiring shared FRR route maps, per-peer `localASN` overrides, or VRF-isolated fabric routing.

## Primary References

- [Cilium 1.20.6 Documentation — BGP Control Plane](https://docs.cilium.io/en/stable/network/bgp-control-plane/bgp-control-plane/)
- [Cilium 1.20.6 Documentation — BGP Control Plane Resources (`CiliumBGPClusterConfig`, `CiliumBGPAdvertisement`, `CiliumBGPNodeConfigOverride`)](https://docs.cilium.io/en/stable/network/bgp-control-plane/bgp-control-plane-configuration/)
- [MetalLB Release Notes (`0.16.0–0.16.2`, `FRR-K8s` Default)](https://metallb.universe.tf/release-notes/)
- [MetalLB GitHub Releases (`0.16.2`, November 4, 2026)](https://github.com/metallb/metallb/releases)
- [Talos Linux v1.14+ Documentation — MetalLB BGP with Talos Native BGP & `FRR-K8s`](https://docs.siderolabs.com/talos/v1.14/networking/bgp/metallb)
- [Talos OS on Proxmox & Bare-Metal Guide (Native VIP vs. Kube-VIP)](https://blog.tazlab.net/guides/talos-proxmox-complete-guide/) — January 7, 2026.
