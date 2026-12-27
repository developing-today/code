# Istio Ambient `1.32` `ztunnel` & `agentgateway` vs. Cilium `1.20` Gateway API & SPIRE on Talos Linux (2026)

- **Slug**: `istio-ambient-132-ztunnel-and-agentgateway-vs-cilium-120-gateway-api-and-spire-on-talos-2026`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Stage**: `r2` (Deep Dive)
- **Batch**: `research-library-lane4-b046-v1`
- **Last Verified**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Issue Reference**: `Refs #20785`

## Executive Summary

On immutable **Talos Linux (`v1.14`–`v1.15`)** clusters running Kubernetes `1.35`–`1.37`, operators choosing a zero-trust service mesh and L7 Gateway API stack face a concrete architectural fork: **(A) Cilium `1.20` CNI + Istio Ambient `1.32.2` (`ztunnel` + Envoy/`agentgateway` waypoints)** versus **(B) Cilium `1.20` all-in-one (eBPF WireGuard/SPIRE mutual auth + Cilium Gateway API + Tetragon `1.8`)**. Both avoid per-pod Envoy sidecars, yet their operational boundaries differ sharply. **Cilium all-in-one** minimizes moving parts and kernel-to-userspace hops for standard L3/L4 + north-south Gateway API clusters, while **Istio Ambient `1.32.2`** delivers richer L4/L7 `AuthorizationPolicy` diagnostics, weighted waypoint canaries, FIPS 140-3 mode, and an experimental **`istio-agentgateway-waypoint`** `GatewayClass` purpose-built for AI agent / Model Context Protocol (MCP) and `InferencePool` routing ([Istio `agentgateway` Docs](https://istio.io/latest/docs/ambient/usage/agentgateway/), [Cilium Istio Integration Docs](https://docs.cilium.io/en/latest/network/servicemesh/istio/)). Crucially, chaining Cilium eBPF kube-proxy replacement with Istio Ambient requires exact Helm flags (`socketLB.hostNamespaceOnly: true`, `cni.exclusive: false`) and strict separation of L7 policy enforcement so Cilium's HTTP proxy does not break Istio's mTLS/HBONE streams.

## Architecture, History & Stack Evolution (2025–2026)

1. **Istio Ambient `1.31`–`1.32.2` (Nov–Dec 2026)**:
   - Splits L4 zero-trust mTLS/HBONE into a per-node **Rust `ztunnel`** DaemonSet (`ZTUNNEL_RESOURCE_CPU_LIMIT`/`REQUEST` worker sizing in `1.31.0`) and optional per-namespace/service L7 **waypoint** proxies (Envoy or `agentgateway`).
   - Added weighted waypoint canaries (`istio.io/use-waypoint-canary`), `ENABLE_INGRESS_WAYPOINT_ROUTING` enabled by default in `1.32.x`, CNI `nft` JSON-check fallback to `iptables` (`#60328`), SPIRE CSI workload-socket fixes (`#60108`), and ARM64 fixes (`1.31.2` `aws-lc-rs` `RNDR` `SIGTRAP` fix; `1.32.2` ARM64 page-size fix) ([Istio Supported Releases](https://istio.io/latest/docs/releases/supported-releases/), [Istio 1.31.0 Change Notes](https://istio.io/latest/news/releases/1.31.x/announcing-1.31/change-notes/)).
   - **Experimental `agentgateway` Integration**: Installed via `istioctl install --set profile=ambient --set values.pilot.env.PILOT_ENABLE_AGENTGATEWAY=true`, registering `istio-agentgateway` (ingress) and `istio-agentgateway-waypoint` (east-west L7 waypoint) `GatewayClass`es configured over xDS from Gateway API (`Gateway`, `HTTPRoute`, `GRPCRoute`, `TCPRoute`, `TLSRoute`, and `InferencePool` from Gateway API Inference Extension). Coexists per-`Gateway` with Envoy waypoints ([Istio `agentgateway` Docs](https://istio.io/latest/docs/ambient/usage/agentgateway/)).
2. **Cilium `1.20` + SPIRE + Tetragon `1.8` on Talos**:
   - Replaces `kube-proxy` with eBPF socket-level load balancing, provides L3/L4 `CiliumNetworkPolicy`, native WireGuard/IPsec node encryption, SPIRE-backed mutual authentication, Gateway API (`ExternalAuth`, `TCPRoute`), and eBPF runtime enforcement via Tetragon `1.8`—all with zero additional mesh control plane. See [Cilium 1.18–1.20 & Tetragon 1.8](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md).

## Head-to-Head Comparison on Talos Linux (`v1.14`–`v1.15`)

| Dimension                       | Cilium `1.20` CNI + Istio Ambient `1.32.2`                                                                | Cilium `1.20` All-in-One (+ SPIRE + Tetragon `1.8`)                             | Operational Trade-Off                                                                               |
| :------------------------------ | :-------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------------------- |
| CNI / kube-proxy on Talos       | `kubeProxyReplacement: true` **requires** `socketLB.hostNamespaceOnly: true` and `cni.exclusive: false`   | Native eBPF `kubeProxyReplacement: true` (`cni.exclusive: true`, full socketLB) | Chaining disables pod-namespace eBPF socketLB so Istio CNI can redirect traffic to `ztunnel`        |
| L4 mTLS & Identity              | Per-node Rust `ztunnel` HBONE mTLS + native SPIFFE/SPIRE (`#60108` CSI fix)                               | Cilium WireGuard/IPsec + SPIRE mutual auth handshake                            | Istio gives per-connection L4 SPIFFE identity & rich status; Cilium stays in-kernel with fewer hops |
| L7 AuthZ & `EXT_AUTHZ`          | `AuthorizationPolicy` (`trustDomains` fixed in `1.32.1`) + Envoy/`agentgateway` `EXT_AUTHZ` (SpiceDB/OPA) | `CiliumNetworkPolicy` L7 + Gateway API `ExternalAuth` (Envoy DaemonSet)         | **Never** stack Cilium L7 HTTP policy on Istio mTLS traffic; Istio has richer L7 diagnostics        |
| AI / MCP Traffic Routing        | `istio-agentgateway-waypoint` + `InferencePool` (experimental in `1.31`–`1.32`)                           | Standard HTTP/gRPC Envoy Gateway API only (no native MCP-aware waypoint)        | Istio `agentgateway` is purpose-built for MCP tool-call routing & AI inference pools                |
| Resource & Latency Overhead     | `istiod` + per-node Rust `ztunnel` + optional per-namespace Envoy/`agentgateway` waypoint                 | `cilium-agent` + `cilium-envoy` DaemonSet + `tetragon`                          | Cilium all-in-one uses less control-plane RAM on small 3-node homelabs                              |
| Security Patch Floor (Dec 2026) | Must run **`1.32.2+`** (or `1.31.6+`) to fix `CVE-2026-145367` trust-domain bypass & ARM64 page-size bug  | Track Cilium `1.20.x` + Tetragon `1.8.x`                                        | Two separate CVE/upgrade cadences when chaining Cilium + Istio                                      |

## Answering the 4 Key `r2` Questions

1. **CNI Chaining on Talos `v1.14`–`v1.15`**:
   - Per official [Cilium Istio Integration Docs](https://docs.cilium.io/en/latest/network/servicemesh/istio/), running Cilium with full `kube-proxy` replacement alongside Istio Ambient requires setting `kubeProxyReplacement: true`, `socketLB.hostNamespaceOnly: true`, and `cni.exclusive: false` (or keeping `kube-proxy` with `kubeProxyReplacement: false`). Without `socketLB.hostNamespaceOnly: true`, Cilium's pod-namespace socket load balancer bypasses Istio's `ztunnel` redirection. On Talos, Istio `1.31.0+`'s CNI `nft` JSON auto-detection (`#60328`) avoids hard failures when `nft` capabilities vary, though operators must still grant the `istio-cni-node` DaemonSet the required Talos `PodSecurity` exemptions (`privileged` / `kube-system` or `istio-system`).
2. **L4/L7 AuthZ Fidelity & Critical Layering Failure Mode**:
   - **Never mix Cilium L7 HTTP policies with Istio Ambient mTLS**: Cilium's official docs demonstrate that applying a Cilium L7 HTTP `CiliumNetworkPolicy` on Istio-ambient-enrolled pods breaks all connectivity because Cilium's L7 proxy intercepts and interferes with Istio's mTLS-encrypted HBONE connections ([Cilium Istio Docs](https://docs.cilium.io/en/latest/network/servicemesh/istio/)). Use Cilium strictly for L3/L4 network boundaries (`CiliumNetworkPolicy` L4) and let Istio waypoints own all L7 HTTP/gRPC/MCP policy + `EXT_AUTHZ` to SpiceDB/OPA.
   - **Post-`1.32.1` Trust-Domain Audit**: Before trusting L4 `trustDomains`/`notTrustDomains` in `AuthorizationPolicy`, verify the cluster runs `1.32.2+` (fixing `CVE-2026-145367` where `ztunnel` silently ignored trust-domain matchers) ([Istio 1.32.1 Trust-Domain Analysis](https://aicassindra.com/blogs/distributed/istio_1_32_1_ztunnel_trust_domain_policies.html)).
3. **Resource Overhead & Latency**:
   - On a 3-node Threadripper homelab, Cilium all-in-one avoids running `istiod`, `istio-cni-node`, `ztunnel`, and per-namespace waypoint pods. When east-west L7 routing or fine-grained SPIFFE diagnostics are needed (community operators note Cilium mesh can surface opaque TCP resets compared to Istio's richer status reporting), Istio Ambient's Rust `ztunnel` keeps L4 overhead low and only pays Envoy/`agentgateway` memory in namespaces that explicitly opt into `istio.io/use-waypoint` ([Reddit `r/kubernetes` Talos Ambient](https://www.reddit.com/r/kubernetes/comments/1o8ifky/has_anyone_successfully_deployed_istio_in_ambient/)).
4. **AI / MCP Traffic via `agentgateway`**:
   - `istio-agentgateway-waypoint` is **explicitly marked experimental** in Istio `1.31`–`1.32` ("intended for evaluation purposes only") ([Istio `agentgateway` Docs](https://istio.io/latest/docs/ambient/usage/agentgateway/)). Because `GatewayClass` is selected per `Gateway`, `Fleet` can run stable Envoy waypoints for core infrastructure while testing `istio-agentgateway-waypoint` selectively on an isolated MCP/inference namespace (`kubectl label service <svc> istio.io/use-waypoint=agentgateway-waypoint`).

## Cross-Platform, Wasm & Android Implications

- **ARM64 Homelab & Edge Nodes**: Pin Istio to **`1.32.2+`** on ARM64 Linux nodes so both the `aws-lc-rs` `RNDR` `SIGTRAP` fix (`1.31.2`) and the `ztunnel` ARM64 page-size fix (`1.32.2`) are present.
- **Wasm L7 Filters**: Envoy waypoints support Proxy-Wasm filters for custom auth/telemetry, whereas `agentgateway` is a separate non-Envoy data plane programmed strictly via Gateway API over xDS—do not assume Envoy `EnvoyFilter` or Proxy-Wasm extensions carry over to `agentgateway`.

## Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **Homelab / Core `Fleet` Default (Simplicity First)**: Start with **Cilium `1.20` all-in-one (eBPF `kubeProxyReplacement: true` + WireGuard + SPIRE + Cilium Gateway API + Tetragon `1.8`)** on Talos `v1.14`–`v1.15` for baseline clusters hosting `id` relays, `Launchpad`, and `Super` control planes—lowest RAM footprint, single upgrade lifecycle, and native eBPF socketLB.
- **When to Layer Istio Ambient `1.32.2+` on Top of Cilium**: Add Istio Ambient (`socketLB.hostNamespaceOnly: true`, `cni.exclusive: false`) on dedicated multi-tenant `Fleet` / `Super` agent clusters once you need (a) weighted L7 waypoint canaries, (b) `EXT_AUTHZ` to SpiceDB/OPA with detailed mesh telemetry, (c) FIPS 140-3 mTLS mode, or (d) staging evaluation of `istio-agentgateway-waypoint` + `InferencePool` for MCP agent tool-call routing.
- **`Roc` & `id` Services**: Keep application pods completely mesh-agnostic (standard HTTP/gRPC/QUIC) so workloads move cleanly between Cilium-only and Cilium+Istio-Ambient clusters without sidecar injection or app changes.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**:
  - Cilium + Istio Ambient with `kubeProxyReplacement: true` requires `socketLB.hostNamespaceOnly: true` and `cni.exclusive: false`, and applying Cilium L7 HTTP network policy over Istio Ambient mTLS breaks connectivity ([Cilium Istio Docs](https://docs.cilium.io/en/latest/network/servicemesh/istio/)).
  - Istio `1.32.2` supports Kubernetes `1.33`–`1.37`, Gateway API `v1.6.1`, and Envoy `release/v1.40`; `1.32.1` fixed `CVE-2026-145367` (`ztunnel` trust-domain policy bypass) and `1.32.2` fixed `ztunnel` ARM64 page-size handling ([Istio Supported Releases](https://istio.io/latest/docs/releases/supported-releases/), [Istio 1.32.1 Trust-Domain Analysis](https://aicassindra.com/blogs/distributed/istio_1_32_1_ztunnel_trust_domain_policies.html)).
  - `agentgateway` in Istio (`PILOT_ENABLE_AGENTGATEWAY=true`) is an **experimental** non-Envoy data plane registering `istio-agentgateway` and `istio-agentgateway-waypoint` `GatewayClass`es supporting `Gateway`, `HTTPRoute`, `GRPCRoute`, `TCPRoute`, `TLSRoute`, and `InferencePool` ([Istio `agentgateway` Docs](https://istio.io/latest/docs/ambient/usage/agentgateway/)).
- **Community / Operator Reports**:
  - Operational reports favoring Istio over Cilium mesh for clearer L4/L7 error diagnostics vs. silent TCP resets are community-reported ([Reddit `r/kubernetes`](https://www.reddit.com/r/kubernetes/comments/1o8ifky/has_anyone_successfully_deployed_istio_in_ambient/)); validate p99 latency and RAM delta on our own Talos nodes before promoting to production.
- **Speculation**:
  - Graduation timeline for `istio-agentgateway-waypoint` from experimental to Beta/GA in future Istio `1.33`+ releases is not yet announced; treat it as staging-only for MCP evaluation.

## Cross-Links & Primary Citations

- **Parent `r2` Deep Dive**: [Istio Ambient Mesh (`1.30`–`1.32.2`, 2025–2026)](./istio-ambient-mesh-130-to-132-2-2025-2026-rust-ztunnel-weighted-waypoint-canaries-agentgateway-trust-domain-authz-and-fips-140-3-2026.md)
- **Related Lane 4 Notes**:
  - [Cilium 1.18–1.20 & Tetragon 1.8 (2025–2026)](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
  - [Talos Linux v1.12–v1.14 & v1.15-alpha (2026)](../infra-and-databases/talos-linux-v112-to-v114-and-v115-alpha-2026-sandboxd-image-factory-only-installers-lockdown-integrity-and-omni-version-floor-2026.md)
- **Primary External Sources**:
  - [Istio Docs — Use `agentgateway` (Ingress & Ambient Waypoint)](https://istio.io/latest/docs/ambient/usage/agentgateway/)
  - [Cilium Docs — Integration with Istio (Ambient & `socketLB.hostNamespaceOnly`)](https://docs.cilium.io/en/latest/network/servicemesh/istio/)
  - [Istio Supported Releases](https://istio.io/latest/docs/releases/supported-releases/)
  - [Istio 1.31.0 Change Notes (`#60328` `nft`, `#60108` SPIRE CSI)](https://istio.io/latest/news/releases/1.31.x/announcing-1.31/change-notes/)
  - [Istio 1.32.1 `ztunnel` Trust-Domain Policy Analysis (`CVE-2026-145367`)](https://aicassindra.com/blogs/distributed/istio_1_32_1_ztunnel_trust_domain_policies.html)
