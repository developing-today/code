---
slug: iroh-1-0-blobs-connection-pool-and-hash-acl-for-id
title: "Designing an Iroh 1.0 ConnectionPool & EventMask Hash-ACL Blob Server for id"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md
---

# Designing an `Iroh 1.0` `ConnectionPool` & `EventMask` Hash-ACL Blob Server for `id`

## Starter Summary

Applies [`Iroh 1.0` + `iroh-blobs` `ConnectionPool` and `EventMask` hash-gated provider events](iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md) to `id`'s content-addressed peer blob sync.

## Key Questions for `r2` Promotion

1. **Hash ACL Integration**: Connect `EventMask` `Get` authorization checks to `id`'s document membership/ReBAC graph.
2. **Pool Sizing**: Tune `idle_timeout` and `max_connections` for desktop vs. mobile Android battery constraints.

## Primary Citations

- [Iroh Blog — `iroh-blobs 0.95` New Features](https://www.iroh.computer/blog/iroh-blobs-0-95-new-features)
