---
slug: cilium-120-gateway-api-and-tetragon-18-on-talos-homelab
title: "Deploying Cilium 1.20 (Gateway API ExternalAuth, UDPRoute, Multi-Pool IPAM) & Tetragon v1.8 on Talos"
category: databases-authz-infra
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md
---

# Deploying `Cilium 1.20` (`Gateway API ExternalAuth`, `UDPRoute`, Multi-Pool IPAM) & `Tetragon v1.8` on `Talos`

## Starter Summary

Applies [`Cilium 1.18`–`1.20` and `Tetragon v1.8`](cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md) to the Talos Linux Threadripper cluster (`Fleet`, `LINSTOR`, `ComfyUI`, `WebTransport` relays).

## Key Questions for `r2` Promotion

1. **Edge AuthZ & UDP Routing**: Wire `Cilium 1.20` `ExternalAuth` to `SpiceDB`/`OpenFGA` and route `QUIC`/`NATS` via `UDPRoute`/`TCPRoute`.
2. **Storage Isolation**: Use stable Multi-Pool IPAM + Encrypted Overlay to separate `LINSTOR`/`DRBD` replication traffic cleanly, and deploy `Tetragon v1.8` in audit mode first.

## Primary Citations

- [Cilium Official Release Blog](https://cilium.io/blog/categories/release/)
