---
slug: cilium-120-gateway-api-and-tetragon-18-on-talos-homelab
title: "Deploying Cilium 1.20 (Gateway API ExternalAuth, UDPRoute, Multi-Pool IPAM) & Tetragon v1.8 on Talos"
category: databases-authz-infra
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-06-27"
related_items:
  - cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md
---

# Deploying `Cilium 1.20` (`Gateway API ExternalAuth`, `UDPRoute`, Multi-Pool IPAM) & `Tetragon v1.8` on `Talos`

- **Status**: `r2` (promoted primary-source deployment & architecture guide)
- **Lane**: Lane 4 — Databases, AuthZ & Infra
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [`Cilium 1.18`–`1.20` and `Tetragon v1.8`](cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)

## 1. Executive Summary

Deploying **Cilium `1.20`** alongside **Tetragon `v1.8`** on an immutable **Talos Linux** Threadripper homelab cluster consolidates kube-proxy replacement, L4/L7 Gateway API ingress (including `ExternalAuth`, `TCPRoute`, and `UDPRoute`), Multi-Pool IPAM storage network isolation, and eBPF kernel runtime enforcement into a single control stack. Cilium `1.20` promotes **Multi-Pool IPAM** to stable, adds Gateway API `ExternalAuth` and `TCPRoute`/`UDPRoute`, and raises the minimum Gateway API CRD requirement to **`v1.6.1`** (due to `TLSRoute` graduating from `v1alpha2` to `v1`) ([Cilium Release Blog](https://cilium.io/blog/categories/release/), [Cilium Upgrade Guide](https://docs.cilium.io/en/latest/operations/upgrade/)). Tetragon `v1.8` adds **stateful runtime policies** that react to earlier kernel events, command-line argument and uprobe caller filtering, runtime function replacement, and workload-scoped policy domains ([Cilium Release Blog](https://cilium.io/blog/categories/release/)).

This runbook specifies the exact Talos bootstrap posture, Gateway API + `ExternalAuth` wiring for `SpiceDB`/`OpenFGA`, Multi-Pool IPAM segmentation for `LINSTOR`/`DRBD` replication, audit-first Tetragon rollout, and critical `1.20` upgrade gotchas (`TLSRoute` Experimental CRD requirement, `v1.20.0`–`1.20.4` IPsec internal-IP bug fixed in `v1.20.5`, and strict `static-cnp-path` validation).

## 2. Architecture, History & Evolution

### 2.1 Talos Linux + Cilium `kubeProxyReplacement` Foundation

Because Talos Linux is an immutable, API-driven OS with no SSH shell or host package manager, CNI and kube-proxy configuration must be declared in Talos machine config before cluster bootstrap ([OneUptime Talos + Cilium Guide](https://oneuptime.com/blog/post/2026-03-03-replace-kube-proxy-with-cilium-on-talos-linux/view)):

1. **Disable default CNI and `kube-proxy`** in Talos machine config (`cluster.proxy.disabled: true`, `cluster.network.cni.name: none`).
2. **Install Cilium `1.20.5+`** via Helm with `kubeProxyReplacement: true` and explicit `k8sServiceHost` / `k8sServicePort` pointing at the Talos control-plane VIP so eBPF handles ClusterIP, NodePort, and LoadBalancer routing in $O(1)$ map lookups rather than $O(N)$ `iptables` chains.
3. **CNI standard `v1.0.0`**: Cilium `1.20` defaults to CNI specification `v1.0.0`; any custom CNI JSON configs should be aligned to `1.0.0` ([Cilium Upgrade Guide](https://docs.cilium.io/en/latest/operations/upgrade/)).

### 2.2 Cilium `1.20` Breaking Changes & Deprecations to Plan Around

Upgrading or greenfield-deploying `1.20` carries five concrete operational gates documented in the official upgrade guide ([Cilium Upgrade Guide](https://docs.cilium.io/en/latest/operations/upgrade/)):

- **Gateway API `v1.6.1` minimum & `TLSRoute` Experimental CRDs**: Cilium `1.20` requires Gateway API `v1.6.1+` because `TLSRoute` graduated from `v1alpha2` to `v1`. Clusters with existing `v1alpha2` `TLSRoute` objects **must** install the `v1.6.1` **Experimental** CRD bundle (which retains `v1alpha2`); installing the Standard bundle causes `kube-apiserver` to fail reading existing `TLSRoute` objects from `etcd`.
- **IPsec `--use-cilium-internal-ip-for-ipsec` regression (`v1.20.0`–`v1.20.4`)**: Versions `1.20.0` through `1.20.4` silently ignored `--use-cilium-internal-ip-for-ipsec` and fell back to Kubernetes `InternalIP`. The flag is honored again in **`v1.20.5+`**, so homelab clusters using IPsec encrypted overlays should start directly on `v1.20.5+` (and rotate IPsec keys if upgrading from an affected patch).
- **Removed legacy APIs**: `cilium.io/v2alpha1` BGP CRDs and `Envoy Go Extensions (proxylib)` (`kafka`, `l7`, `l7proto` subfields) are removed in `1.20`. `CiliumNodeConfig` must use `cilium.io/v2`.
- **Strict `static-cnp-path` validation**: Disk-based `CiliumNetworkPolicy` / `CiliumClusterwideNetworkPolicy` files are now strictly validated against CRD schemas; invalid files cause the Cilium agent to exit at startup or on runtime modification. Always dry-run with `kubectl apply --dry-run=server --validate=strict -f <file>`.
- **Mutual Auth deprecation**: Cilium's built-in SPIRE-based mutual authentication is deprecated in `1.20` in favor of **Ztunnel Transparent Encryption (Beta)**—reinforcing the decision to keep workload mTLS cleanly decoupled via SPIFFE/SPIRE or Ztunnel rather than Cilium's deprecated mutual-auth hook.

## 3. Mechanics, Protocols & Homelab Topology

### 3.1 Edge AuthZ (`ExternalAuth`) & L4/UDP Routing (`UDPRoute` / `TCPRoute`)

Cilium `1.20` Gateway API support enables a unified ingress tier on the Threadripper cluster without running a separate Envoy Gateway or NGINX Ingress controller:

| Traffic Class              | Gateway API Resource         | Target Workload                           | Auth / Security Posture                                                                       |
| -------------------------- | ---------------------------- | ----------------------------------------- | --------------------------------------------------------------------------------------------- |
| **HTTP/HTTPS Apps**        | `HTTPRoute` + `ExternalAuth` | `id`, `Super`, `Launchpad`, `ComfyUI` UI  | Delegates ext-authz gRPC check to Kanidm OIDC + `SpiceDB`/`OpenFGA` gateway adapter           |
| **WebTransport / QUIC**    | `UDPRoute`                   | `id` / `Fleet` WebTransport & Iroh relays | Direct UDP forwarding with eBPF Maglev/session affinity; TLS terminated at QUIC endpoint      |
| **NATS / Postgres / gRPC** | `TCPRoute` / `TLSRoute`      | `NATS`, `CockroachDB`, `SpiceDB`          | SNI-based passthrough (`TLSRoute`) or L4 `TCPRoute` restricted to internal LAN/WireGuard CIDR |

### 3.2 Multi-Pool IPAM + Encrypted Overlay for `LINSTOR` / `DRBD`

With **Multi-Pool IPAM** stable in Cilium `1.20`, pods can be assigned IP addresses from distinct `CiliumPodIPPool` CIDRs via namespace or pod annotations (`ipam.cilium.io/ip-pool`):

1. **`default-workload-pool` (e.g., `10.244.0.0/16`)**: General `Fleet`, `id`, `Super`, and `ComfyUI` pods.
2. **`storage-repl-pool` (e.g., `10.245.0.0/16`)**: Dedicated to `LINSTOR` satellites and `DRBD` replication pods, allowing crisp `CiliumNetworkPolicy` L3/L4 isolation so application pods can never reach raw DRBD replication ports (`7000–7999`), while WireGuard/IPsec transparent encryption protects inter-node replication traffic.
3. **`gpu-worker-pool` (e.g., `10.246.0.0/16`)**: Isolates headless `ComfyUI` / inference workers with strict egress allowlists (model cache + artifact store only).

### 3.3 Audit-First `Tetragon v1.8` Rollout on Talos

Tetragon `v1.8` introduces **stateful `TracingPolicy` rules** (correlating sequences of syscalls/events), command-line argument and uprobe caller filtering, runtime function replacement, and workload-scoped selectors ([Cilium Release Blog](https://cilium.io/blog/categories/release/)). On Talos:

1. **Phase 1 — Audit / Telemetry Only**: Deploy `Tetragon v1.8` DaemonSet with `TracingPolicy` rules logging `execve`, sensitive file opens (`/var/run/secrets/kubernetes.io/serviceaccount/token`, `/etc/shadow`), and unexpected outbound sockets from `ComfyUI` custom-node pods—with **no** `Sigkill` actions enabled.
2. **Phase 2 — Scoped Enforcement**: After 7–14 days of zero false positives in Hubble + Tetragon JSON logs, attach workload-scoped enforcement policies strictly to high-risk namespaces (`comfyui-workers`, public `launchpad` sandboxes), keeping `kube-system` and `linstor` in audit-only mode to avoid self-inflicted storage outages.

## 4. Trade-Offs, Failure Modes & Performance Considerations

- **Single-hop minor upgrades only**: Cilium only tests upgrades and rollbacks between consecutive minor releases (e.g., `1.19` → `1.20`); skipping minors risks BPF map schema incompatibilities ([Cilium Upgrade Guide](https://docs.cilium.io/en/latest/operations/upgrade/)).
- **ExternalAuth latency amplification**: Synchronous `ExternalAuth` calls on every HTTP request add a gateway-to-AuthZ round trip. Mitigate by validating Kanidm OIDC JWT signatures locally at the auth adapter and passing `ZedToken`s to `SpiceDB` over persistent gRPC pools (skipping `ExternalAuth` on immutable static assets).
- **Tetragon `Sigkill` blast radius**: Overly broad `TracingPolicy` selectors can kill Talos system extensions or `LINSTOR` storage helpers during legitimate device ioctls; always use `v1.8` workload-scoped selectors and verify in audit mode first.
- **Cross-platform / Wasm / Android implications**:
  - **Browser / Wasm (`id`, `Super`, `Launchpad`)**: `UDPRoute` enables native HTTP/3 and WebTransport relays on the homelab edge, lowering connection-setup latency for Wasm sync clients.
  - **Android**: Mobile clients roaming between Wi-Fi and cellular benefit from QUIC connection migration routed cleanly through Cilium `UDPRoute` without dropping active sync sessions.

## 5. Evidence Classification

- **Verified Facts**:
  - Cilium `1.20` introduces Gateway API `ExternalAuth`, `TCPRoute`/`UDPRoute`, stable Multi-Pool IPAM, CNI `v1.0.0` default, strict `static-cnp-path` CRD validation, removal of `v2alpha1` BGP CRDs and Envoy Go Extensions (`proxylib`), deprecation of Cilium mutual authentication in favor of Ztunnel Transparent Encryption (Beta), and requires Gateway API `v1.6.1+` (Experimental bundle if existing `v1alpha2` `TLSRoute` resources exist) ([Cilium Release Blog](https://cilium.io/blog/categories/release/), [Cilium Upgrade Guide](https://docs.cilium.io/en/latest/operations/upgrade/)).
  - Cilium `v1.20.0`–`v1.20.4` silently ignored `--use-cilium-internal-ip-for-ipsec`; fixed in `v1.20.5` ([Cilium Upgrade Guide](https://docs.cilium.io/en/latest/operations/upgrade/)).
  - Tetragon `v1.8` introduces stateful policies reacting to earlier events, command-line argument and uprobe caller filtering, runtime function replacement, source-isolated domains, and workload-scoped selectors ([Cilium Release Blog](https://cilium.io/blog/categories/release/)).
  - Replacing `kube-proxy` with Cilium on Talos requires `cluster.proxy.disabled: true` and `cluster.network.cni.name: none` in Talos machine config plus `kubeProxyReplacement: true` in Cilium Helm values ([OneUptime Talos + Cilium Guide](https://oneuptime.com/blog/post/2026-03-03-replace-kube-proxy-with-cilium-on-talos-linux/view)).
- **Vendor / Upstream Claims**:
  - Cilium documentation and guides emphasize constant-time eBPF service routing compared to `iptables` `kube-proxy` degradation at high service counts ([OneUptime Talos + Cilium Guide](https://oneuptime.com/blog/post/2026-03-03-replace-kube-proxy-with-cilium-on-talos-linux/view)).
- **Speculation / Open Engineering Questions**:
  - Exact throughput impact of WireGuard vs. IPsec encrypted overlays on `LINSTOR`/`DRBD` 10GbE/25GbE Threadripper NICs under Cilium `1.20.5+` has not yet been benchmarked locally.
  - Whether `ExternalAuth` should call a thin Rust ext-authz shim backed by `SpiceDB` or `OpenFGA` depends on the final ReBAC engine selection for `Fleet`.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`Fleet` & Homelab**: Provides the unified Talos networking and kernel-security blueprint—`kubeProxyReplacement`, Multi-Pool IPAM isolation for `LINSTOR`/`DRBD` and GPU workers, and audit-first `Tetragon v1.8` policies.
- **`id` & `Super`**: `UDPRoute` unlocks direct QUIC/WebTransport relay routing for peer-to-peer sync, while `ExternalAuth` enforces centralized session and ReBAC checks at the cluster edge.
- **`Launchpad`**: Workload-scoped Tetragon `v1.8` policies harden untrusted build/preview containers without interfering with core platform namespaces.
- **`Roc`**: Sandboxed Roc compilation/test runners on `Fleet` workers can be constrained via dedicated IPAM pools and Tetragon egress/exec audit rules.

## 7. Primary Citations & Cross-Links

- [Cilium Official Release Blog](https://cilium.io/blog/categories/release/)
- [Cilium Upgrade Guide (`1.20` Notes)](https://docs.cilium.io/en/latest/operations/upgrade/)
- [How to Replace `kube-proxy` with Cilium on Talos Linux — OneUptime](https://oneuptime.com/blog/post/2026-03-03-replace-kube-proxy-with-cilium-on-talos-linux/view)
- Related catalog entry: [`Cilium 1.18`–`1.20` and `Tetragon v1.8`](cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
