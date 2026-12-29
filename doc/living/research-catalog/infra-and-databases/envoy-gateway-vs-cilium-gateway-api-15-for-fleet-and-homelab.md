---
slug: envoy-gateway-vs-cilium-gateway-api-15-for-fleet-and-homelab
title: "Choosing Envoy Gateway vs. Cilium Gateway API 1.5 for Fleet & Homelab Post-Ingress-NGINX"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - kubernetes-gateway-api-15-ingress-nginx-march-2026-retirement-and-envoy-vs-cilium-2026.md
  - blockstor-and-piraeus-ha-controller-on-talos-threadripper-cluster.md
  - cedar-413-plus-spicedb-hybrid-authz-for-fleet-and-id.md
---

# Choosing `Envoy Gateway` vs. `Cilium` `Gateway API 1.5` for `Fleet` & Homelab Post-`Ingress-NGINX`

## Executive Summary

Following Kubernetes SIG Network's **March 2026 retirement of `Ingress-NGINX`** and the **February 27, 2026** release of **`Gateway API 1.5`**, clusters running `Cilium` as their CNI face a decisive architectural fork: enable `Cilium`'s built-in Gateway API controller (zero extra control-plane pods, unified eBPF observability) or run **`Cilium` strictly for L3/L4 CNI + `kube-proxy` replacement** while deploying **`Envoy Gateway` (`v1.5+`)** as a decoupled L7 ingress plane. For **`Fleet`** and **`Talos Linux`** homelab clusters, **decoupled `Cilium` CNI + `Envoy Gateway`** is the safer default: it isolates L7 proxy CVE patching from cluster-wide CNI restarts, provides 100% open-source OIDC, JWT deferral, and rate limiting without enterprise paywalls, avoids Cilium's shared per-node Envoy multi-tenant blast radius, and pairs cleanly behind `cloudflared` tunnels.

## Architecture, History & Evolution

1. **Post-`Ingress-NGINX` Transition (2026)**:
   - `Ingress-NGINX` reached end-of-life in March 2026 with no further security patches, pushing Kubernetes operators toward `Gateway API 1.5` (`GatewayClass`, `Gateway`, `HTTPRoute`, `GRPCRoute`, `BackendTLSPolicy`, and cross-namespace `ReferenceGrant`).
2. **Two Distinct Data-Plane Topologies**:
   - **`Envoy Gateway` (`v1.5+`, Decoupled Proxy-Per-Gateway)**: A standalone Kubernetes controller reconciles Gateway API resources plus Envoy-native policy CRDs (`SecurityPolicy`, `BackendTrafficPolicy`, `ClientTrafficPolicy`, `EnvoyPatchPolicy`) and provisions dedicated Envoy `Deployment` pods per `Gateway` (or per `GatewayClass`). In `v1.5.0`, Envoy Gateway merged `xds-translator` and `xds-server` into a single `xds` runner, added OIDC-to-JWT bearer deferral, `BackendTLSPolicy` SAN validation, zone-aware routing, active health-check `initialJitter`, and introduced `XDSNameSchemeV2` (port/protocol listener naming, opt-in in `v1.5`, default in `v1.10`).
   - **`Cilium` Gateway API (CNI-Coupled Per-Node Shared Envoy)**: The `cilium-operator` translates Gateway API objects into `CiliumEnvoyConfig` CRDs consumed by `cilium-agent` DaemonSets on every node. Incoming traffic to a Gateway `Service` (or `hostNetwork` listener since Cilium `1.16`, selectable via `nodes.matchLabels`) is transparently intercepted into a **single shared Envoy instance per node** using kernel **TPROXY** (`bpf.tproxy=false` relies on `iptables` + netfilter modules; `bpf.tproxy=true` beta replaces `iptables` with eBPF).

## Mechanics, Protocols & State Models

### Blast Radius & Upgrade Coupling

- **Decoupled (`Cilium` CNI + `Envoy Gateway`)**: Upgrading Envoy for an HTTP/2 or TLS CVE rolls only the `Envoy Gateway` proxy `Deployment` pods—pod-to-pod networking, eBPF service load balancing, and `NetworkPolicy` enforcement remain untouched. Separate `Gateway` resources map to separate Envoy pods, giving hard process/memory isolation between public internet routes and internal homelab/admin routes.
- **All-in-One (`Cilium` Gateway API)**: Gateway API reconciliation lives inside `cilium-operator` and `cilium-agent`. Upgrading the L7 proxy or reconciler requires rolling the cluster CNI DaemonSet—a higher-risk operation on immutable `Talos Linux` nodes where a CNI regression disrupts all East-West and control-plane traffic simultaneously.

### Cloudflare Tunnel (`cloudflared`) + `HTTPRoute` Ergonomics

Three production patterns exist for bridging Cloudflare Tunnels into a Gateway API cluster:

1. **Recommended (`cloudflared` -> `Envoy Gateway` ClusterIP Service)**: Run a standard, upstream `cloudflared` `Deployment` whose single catch-all ingress rule forwards `*.domain.tld` over internal cluster networking (HTTP/2 or mTLS) to `Envoy Gateway`'s internal `ClusterIP` Service (`externalTrafficPolicy` / LoadBalancer IP unnecessary). `HTTPRoute`, `SecurityPolicy` (OIDC/JWT/rate-limit), and `ReferenceGrant` remain 100% standard and vendor-neutral; `cloudflared` stays a dumb encrypted egress pipe.
2. **Embedded Proxy Controller (`lexfrei/cloudflare-tunnel-gateway-controller`)**: Runs a custom fork of `cloudflared` with an in-process L7 reverse proxy via `OverrideProxy` implementing `HTTPRoute`, `GRPCRoute`, `ReferenceGrant`, `BackendTLSPolicy`, weighted splits, and hot-reloading without `cloudflared` restarts. Eliminates an extra proxy hop, at the cost of tracking a third-party `cloudflared` fork and assuming exclusive ownership of tunnel rules.
3. **Config-Sync Controller (`pl4nty/cloudflare-kubernetes-gateway`)**: Translates basic `HTTPRoute` hostname/path rules into Cloudflare Tunnel ingress configs via API, but lacks full Gateway API Core L7 features (no header routing, filters, or traffic weighting).

## Benchmarks, Performance & Sizing Trade-Offs

| Dimension                         | `Cilium` CNI + `Envoy Gateway` (`v1.5+`)                            | All-in-One `Cilium` Gateway API                                                                   | Operational Impact for `Fleet` & Homelab                                        |
| --------------------------------- | ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| L4 / East-West Forwarding         | `Cilium` eBPF (`kubeProxyReplacement=true`)                         | `Cilium` eBPF (`kubeProxyReplacement=true`)                                                       | Identical kernel-native L4 throughput in both designs                           |
| L7 Proxy Isolation                | Dedicated Envoy `Deployment` per `Gateway`                          | Single shared Envoy instance per node                                                             | `Envoy Gateway` prevents noisy-neighbor & confused-deputy risks                 |
| Upgrade Blast Radius              | L7 proxy rolls independently of CNI                                 | Coupled to `cilium-agent` / `cilium-operator` CNI upgrades                                        | Critical win for `Envoy Gateway` on `Talos Linux`                               |
| Native Open-Source L7 Policies    | OIDC, JWT deferral, Redis/local rate limit, `BackendTLSPolicy`      | Basic Gateway API + `CiliumEnvoyConfig` (raw Envoy JSON)                                          | `Envoy Gateway` eliminates custom Lua/Envoy JSON boilerplate                    |
| Control-Plane Scaling & Footprint | Extra controller + Envoy pods (~25% lower controller RAM in `v1.5`) | Zero extra gateway pods, but etcd `1.5 MB` CEC limit & CPU spikes reported in `gateway-api-bench` | Homelab fits either; `Fleet` multi-tenant scale strongly favors `Envoy Gateway` |
| `Talos Linux` Kernel Reqs         | Standard `Cilium` CNI; Envoy runs as normal unprivileged pod        | Requires TPROXY netfilter modules (or beta `bpf.tproxy=true`)                                     | Fewer kernel-module surprises with `Envoy Gateway`                              |

## Design Trade-Offs & Failure Modes

- **Cilium `gateway-api-bench` Failure Modes (GitHub `#39974`)**: Public benchmarking (`howardjohn/gateway-api-bench`, tracked in `cilium/cilium#39974`) documented several severe failure modes in Cilium's Gateway API implementation:
  1. **Silent `1.5 MB` etcd Ceiling**: Once generated `CiliumEnvoyConfig` objects exceeded etcd's `1.5 MB` object limit, route additions/updates stalled silently without surfacing an error.
  2. **Transient Route-Update Drops & Node Traffic Stalls**: Benchmarks observed temporary downtime during route updates and rare states where node traffic dropped until Envoy restarted (maintainers noted major reconciler refactors requiring benchmark re-runs).
  3. **Shared Per-Node Envoy Multi-Tenancy Risk**: Sharing one Envoy process per node across all `Gateway` resources creates noisy-neighbor resource contention and potential confused-deputy exposure across namespaces.
  4. **Control-Plane CPU Spikes**: At high route counts, Cilium's control plane consumed up to `15x` the CPU of top-performing dedicated implementations.
- **`Talos Linux` TPROXY Trap (`Cilium` Gateway API)**: Official Cilium docs warn that with default `bpf.tproxy=false`, Gateway traffic is transparently routed to Envoy via `iptables` TPROXY; minimal distributions missing required netfilter modules silently time out connections before reaching Envoy unless `bpf.tproxy=true` (beta) is enabled.
- **`Envoy Gateway` `v1.5` -> `v1.10` Breaking Migration**: Any `EnvoyPatchPolicy` or `ExtensionManager` targeting legacy listener names will break when `XDSNameSchemeV2` becomes default; teams must adopt the new port/protocol listener naming early and minimize `EnvoyPatchPolicy` escape hatches.
- **Extra Network Hop**: Decoupled `Envoy Gateway` adds one intra-cluster pod hop (and an extra `Deployment` memory footprint of ~100–250 MB per Gateway) compared to node-local `Cilium` Envoy—negligible for HTTP/gRPC workloads, worth noting only for ultra-low-RAM single-node edge boxes.

## Cross-Platform, Wasm & Android Implications

- **Envoy Wasm / ExtProc Filters**: `Envoy Gateway` natively exposes `EnvoyExtensionPolicy` for Wasm filters, Lua scripts (with configurable validation strictness in `v1.5`), and full-duplex streamed `ExtProc`—letting `Fleet` run Rust-compiled Wasm edge middleware (e.g., capability-token verification or request telemetry) without rebuilding Envoy binaries.
- **Mobile Android & Browser Clients (`HTTP/3`, WebSockets, gRPC-Web)**: `Envoy Gateway` (`ClientTrafficPolicy` + `BackendTrafficPolicy`) cleanly manages ALPN negotiation, TLS SAN validation, WebSocket upgrades, and graceful listener draining without disrupting long-lived Android/browser sync sockets during routine `HTTPRoute` updates.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Fleet`**: Adopt **`Cilium` CNI (`kubeProxyReplacement=true`, `gatewayAPI.enabled=false`) + `Envoy Gateway v1.5+`** as the standard cluster edge stack. Isolate public API `Gateway` pods from internal admin/metrics `Gateway` pods, and enforce OIDC/JWT + rate limiting via `SecurityPolicy` and `BackendTrafficPolicy`.
- **Homelab (`Talos Linux` Threadripper Cluster)**: Point `cloudflared` (running as a standard HA `Deployment`) at `Envoy Gateway`'s internal `ClusterIP` Service so every homelab app is declared via standard `HTTPRoute` manifests without relying on `iptables` TPROXY modules or risking CNI upgrades when tweaking ingress rules.
- **`id`**: Terminate browser WebSocket/WebTransport sync and `id` relay endpoints at `Envoy Gateway` with `BackendTLSPolicy` SAN validation and per-route `ClientTrafficPolicy` connection caps, keeping L7 authz aligned with `Cedar`/`SpiceDB`.
- **`Roc`**: Serve static ROC Arcade Wasm bundles with `COOP`/`COEP` response-header modification filters directly in `HTTPRoute` rules (portable across `Fleet` and local homelab preview clusters).
- **`Launchpad` & `Super`**: Provision ephemeral preview environments and agent-service endpoints via namespace-scoped `HTTPRoute` + `ReferenceGrant` objects without granting application teams `Gateway` or cluster-wide CNI permissions.

## Epistemic Hygiene: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `Ingress-NGINX` retired in March 2026 and `Gateway API 1.5` shipped February 27, 2026 (Kubernetes Blog).
  - `Cilium` Gateway API requires `kubeProxyReplacement=true` and `l7Proxy=true`, forwards to a shared per-node Envoy via TPROXY (`iptables` by default when `bpf.tproxy=false`; eBPF beta when `bpf.tproxy=true`), and supports `hostNetwork` node selectors since Cilium `1.16` (Cilium official documentation).
  - `cilium/cilium#39974` records `howardjohn/gateway-api-bench` findings (including the `1.5 MB` etcd config limit, shared per-node Envoy multi-tenancy risk, route-update drops, and control-plane CPU overhead) alongside maintainer notes that subsequent reconciler refactors require benchmark re-runs.
  - `Envoy Gateway v1.5.0` introduced `XDSNameSchemeV2` (default in `v1.10`), OIDC-to-JWT bearer deferral, `BackendTLSPolicy` SAN validation, zone-aware routing, and `maxConnectionsToAcceptPerSocketEvent` (Envoy Gateway `v1.5.0` release notes).
- **Vendor Claims**:
  - Envoy Gateway maintainers report combining `xds-translator` and `xds-server` into a single `xds` runner reduced control-plane memory usage by up to `25%` (`v1.5.0` release announcement).
  - Cilium positions its unified Gateway API + GAMMA + Hubble stack as reducing operational tool sprawl across L3–L7 networking (`cilium.io`).
- **Speculation / Design Recommendations**:
  - Whether Cilium's post-`#39974` reconciler refactor fully closes the throughput and route-update drop gaps in `gateway-api-bench` remains unverified until an updated public benchmark rerun is published.
  - The recommendation to terminate `cloudflared` directly at an internal `Envoy Gateway` `ClusterIP` Service is an architectural pattern recommendation for `Fleet`/homelab rather than a Cloudflare-certified reference benchmark.

## Related Catalog Entries

- [`Kubernetes Gateway API 1.5` (Feb 27, 2026), `Ingress-NGINX` March 2026 Retirement & `Envoy Gateway` vs. `Cilium` eBPF Trade-Offs](kubernetes-gateway-api-15-ingress-nginx-march-2026-retirement-and-envoy-vs-cilium-2026.md)
- [Blockstor & Piraeus HA Controller on Talos Threadripper Cluster](blockstor-and-piraeus-ha-controller-on-talos-threadripper-cluster.md)
- [Cedar 4.13 + SpiceDB Hybrid Authorization for `Fleet` & `id`](cedar-413-plus-spicedb-hybrid-authz-for-fleet-and-id.md)

## Primary Citations

- [Kubernetes Blog — `Ingress-NGINX` Before You Migrate & `Gateway API 1.5` (Feb 27, 2026)](https://kubernetes.io/blog/2026/02/27/ingress-nginx-before-you-migrate/)
- [Envoy Gateway — Announcing `v1.5`](https://gateway.envoyproxy.io/news/releases/v1.5/)
- [Envoy Gateway — `v1.5.0` Release Notes](https://gateway.envoyproxy.io/news/releases/notes/v1.5.0/)
- [Cilium Documentation — Gateway API Support (TPROXY, `hostNetwork`, Architecture)](https://docs.cilium.io/en/latest/network/servicemesh/gateway-api/gateway-api/)
- [Cilium — Gateway API & GAMMA Use Case](https://cilium.io/use-cases/gateway-api/)
- [GitHub — `cilium/cilium#39974` Meta Issue: `Gateway-API-Bench`](https://github.com/cilium/cilium/issues/39974)
- [GitHub — `lexfrei/cloudflare-tunnel-gateway-controller`](https://github.com/lexfrei/cloudflare-tunnel-gateway-controller)
- [GitHub — `pl4nty/cloudflare-kubernetes-gateway`](https://github.com/pl4nty/cloudflare-kubernetes-gateway)
