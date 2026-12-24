---
slug: cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026
title: "Cilium (1.18–1.20, Aug 2025 – Jul 2026) & Tetragon v1.8: eBPF Gateway API ExternalAuth & TCPRoute/UDPRoute, Stable Multi-Pool IPAM, Encrypted Overlay & Stateful Runtime Enforcement"
category: databases-authz-infra
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - cilium-120-gateway-api-and-tetragon-18-on-talos-homelab.md
  - yugabytedb-2025-2-lts-and-2026-1-sts-ysql-docdb-ybhnsw-bfs-vectors-and-xcluster-dr-2026.md
---

# `Cilium` (`1.18`–`1.20`, Aug 2025 – Jul 2026) & `Tetragon v1.8`: eBPF `Gateway API` `ExternalAuth` & `TCPRoute`/`UDPRoute`, Stable Multi-Pool IPAM, Encrypted Overlay & Stateful Runtime Enforcement

## Summary

Across **`Cilium 1.18`** (Aug 7, 2025), **`Cilium 1.19`** (May 6, 2026), and **`Cilium 1.20`** (Jul 31, 2026) alongside **`Tetragon v1.8`** (2026), the CNCF eBPF networking and security stack closed major Kubernetes infrastructure gaps: graduating **Multi-Pool IPAM** to stable, adding **Encrypted Overlay** and **Ingress Bandwidth Controls**, extending **`Gateway API`** with **`ExternalAuth`** plus **`TCPRoute` / `UDPRoute`**, and introducing **stateful eBPF runtime security policies** with `uprobe` caller filtering in `Tetragon v1.8`.

## Architecture & Release Progression (2025–2026)

- **`Cilium 1.18` (Aug 7, 2025)**:
  - Delivered **Encrypted Overlay** (protecting east-west pod/storage traffic across clusters without extra sidecars), **Ingress Bandwidth Controls**, expanded IPv6 support, and eBPF network-policy performance optimizations.
- **`Cilium 1.19` (May 6, 2026)**:
  - Graduated **Multi-Pool IPAM** to stable (enabling separate CIDR pools per workload tier, e.g., isolating GPU/Comfy workers or `LINSTOR` storage pods from general app pods) alongside network policy and IPv6 upgrades.
- **`Cilium 1.20` (Jul 31, 2026)**:
  - Added **`Gateway API ExternalAuth`** (critical for delegating edge AuthZ to `SpiceDB`/`OpenFGA` or OIDC proxies directly at the Cilium Gateway after `ingress-nginx`'s March 2026 retirement), **`TCPRoute` and `UDPRoute`** (essential for `NATS`, `YugabyteDB`/`CockroachDB`, and `QUIC`/`WebTransport` UDP relays!), and ENI IPAM for IPv6.
- **`Tetragon v1.8` (2026)**:
  - Introduced **stateful eBPF policies** that react to sequences of earlier kernel/userspace events, **command-line argument and `uprobe` caller filtering**, **runtime function replacement**, and cleaner policy scoping via source-isolated domains and workload-scoped selectors.

## Design Trade-Offs & Failure Modes

- **eBPF Kernel & Upgrade Coupling**: Running kube-proxy-free `Cilium` + `Tetragon` on **Talos Linux** delivers ultra-low overhead and unified L3/L4/L7 + runtime enforcement, but requires matching Talos kernel versions and careful Cilium Helm upgrades to avoid transient dataplane drops on active `DRBD`/`LINSTOR` storage links.
- **Stateful Policy Complexity**: `Tetragon v1.8`'s stateful policies and runtime function replacement are powerful enforcement primitives, but misconfigured `Sigkill` or replacement rules can terminate legitimate daemon workloads—always roll out in audit/observe mode first.

## Concrete Relevance to `developing-today/code`

- **Talos Homelab & `Fleet` Networking**: Deploy **[`Cilium 1.20` (`Gateway API ExternalAuth` + `UDPRoute`/`TCPRoute` + Multi-Pool IPAM) and `Tetragon v1.8` audit policies on the Talos Threadripper cluster](cilium-120-gateway-api-and-tetragon-18-on-talos-homelab.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Cilium 1.18` (Aug 7, 2025: Expanded IPv6, Encrypted Overlay, Ingress Bandwidth Controls, policy performance), `Cilium 1.19` (May 6, 2026: Multi-Pool IPAM stable, Network Policy enhancements), `Cilium 1.20` (Jul 31, 2026: Gateway API `ExternalAuth`, `TCPRoute`/`UDPRoute`, ENI IPAM for IPv6), and `Tetragon v1.8` (stateful policies, CLI arg + `uprobe` caller filtering, runtime function replacement, source-isolated domains, workload-scoped selectors) are verified directly from `cilium.io/blog/categories/release/`.

## Primary Citations

- [Cilium Official Release Blog — `Cilium 1.18`, `1.19`, `1.20` & `Tetragon v1.8` (Aug 2025 – Jul 2026)](https://cilium.io/blog/categories/release/)
