---
slug: blockstor-go-linstor-drbd
title: "Blockstor: Go-Native LINSTOR-Compatible Storage System for Kubernetes"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - cozystack-16-talos-115-blockstor-private-cloud.md
  - xcpng-83-lts-xostor-linstor-xo6-2026.md
---

# Blockstor: Go-Native LINSTOR-Compatible Storage System for Kubernetes

## Starter Summary

Open-sourced by the [Cozystack](cozystack-16-talos-115-blockstor-private-cloud.md) team in 2026, **Blockstor** is a from-scratch Go implementation of a LINSTOR-compatible block storage control plane for Kubernetes. It supports LVM and ZFS storage backends with synchronous DRBD replication and exposes a LINSTOR-compatible REST API so existing client tooling (`linstor-csi`, CLI clients, Piraeus workflows) continues working unchanged.

## Key Questions for `r2` Promotion

1. **Memory & Startup Footprint**: How much RAM and cold-start latency does Go-based Blockstor save compared to the JVM-based upstream LINBIT LINSTOR controller/satellite?
2. **API & DRBD Parity**: Which LINSTOR REST endpoints, DRBD 9.3 resync features, thin-snapshot semantics, and satellite failure-recovery paths are implemented vs. stubbed?
3. **Kubernetes-Native State Store**: Does Blockstor store metadata directly in Kubernetes CRDs/etcd (eliminating the separate LINSTOR SQL/H2/etcd DB) and how does it handle etcd watch-storm recovery?
4. **Interoperability**: Can Blockstor interoperate with [XCP-ng XOSTOR](xcpng-83-lts-xostor-linstor-xo6-2026.md) tooling or is it strictly scoped to Kubernetes clusters?

## Primary Citations

- [Cozystack Platform Overview & Blockstor Announcement](https://cozystack.io/topics/platform/)
