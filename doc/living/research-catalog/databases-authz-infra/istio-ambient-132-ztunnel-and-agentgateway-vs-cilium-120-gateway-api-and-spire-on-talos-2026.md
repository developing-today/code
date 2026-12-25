# Istio Ambient `1.32` `ztunnel` & `agentgateway` vs. Cilium `1.20` Gateway API & SPIRE on Talos Linux (2026)

- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Stage**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Batch**: `research-library-lane4-b046-v1`
- **Last Verified**: 2026-12-23
- **Issue Reference**: `Refs #20785`

## Scope & Motivation

Paired with [Istio Ambient Mesh (`1.30`–`1.32.2`)](./istio-ambient-mesh-130-to-132-2-2025-2026-rust-ztunnel-weighted-waypoint-canaries-agentgateway-trust-domain-authz-and-fips-140-3-2026.md), this starter frames a direct architectural comparison for our Talos Linux + Kubernetes `1.35`/`1.36` homelab and `fleet` clusters: running **Cilium `1.20` CNI + Istio Ambient `1.32.2` (`ztunnel` + `agentgateway` waypoints)** vs. **Cilium `1.20` all-in-one (eBPF WireGuard/SPIRE mutual auth + Cilium Gateway API + Tetragon `1.8`)**.

## Key Questions for `r2` Promotion

1. **CNI Chaining on Talos Linux**: Verify Istio CNI node-agent `nftables`/iptables redirection alongside Cilium eBPF kube-proxy replacement (`socketLB.hostNamespaceOnly`) on Talos `v1.14`–`v1.15`.
2. **L4/L7 AuthZ Fidelity**: Compare Istio `AuthorizationPolicy` (post-`1.32.1` trust-domain fix) + external authz (`EXT_AUTHZ` to SpiceDB/OPA) against Cilium `CiliumNetworkPolicy` + Gateway API `ExternalAuth`.
3. **Resource Overhead & Latency**: Measure per-node Rust `ztunnel` + per-namespace waypoint memory/p99 latency vs. pure Cilium eBPF + Envoy DaemonSet.
4. **AI / MCP Traffic (`agentgateway`)**: Evaluate `istio-agentgateway-waypoint` for MCP tool-call inspection and rate limiting across `fleet` agents.

## Cross-Links

- **Parent `r2` Deep Dive**: [Istio Ambient Mesh (`1.30`–`1.32.2`, 2025–2026)](./istio-ambient-mesh-130-to-132-2-2025-2026-rust-ztunnel-weighted-waypoint-canaries-agentgateway-trust-domain-authz-and-fips-140-3-2026.md)
- **Related Lane 4 Notes**:
  - [Cilium 1.18–1.20 & Tetragon 1.8 (2025–2026)](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
  - [Talos Linux v1.12–v1.14 & v1.15-alpha (2026)](../infra-and-databases/talos-linux-v112-to-v114-and-v115-alpha-2026-sandboxd-image-factory-only-installers-lockdown-integrity-and-omni-version-floor-2026.md)
