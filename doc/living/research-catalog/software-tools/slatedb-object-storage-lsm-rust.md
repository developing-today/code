---
slug: slatedb-object-storage-lsm-rust
title: "SlateDB: Rust LSM-Tree Storage Engine Directly Over S3-Compatible Object Storage"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - embedded-graph-databases-2026-ladybugdb-helixdb-post-kuzu.md
---

# SlateDB: Rust LSM-Tree Storage Engine Directly Over S3-Compatible Object Storage

## Starter Summary

Powering [HelixDB](embedded-graph-databases-2026-ladybugdb-helixdb-post-kuzu.md)'s unified graph+vector+BM25 engine, **SlateDB** is an embedded Rust LSM-tree storage engine that persists SSTables and WAL directly to S3-compatible object storage (such as Cloudflare R2), trading local-disk replication complexity for object-store durability and zero-copy cloning.

## Key Questions for `r2` Promotion

1. **Cloudflare R2 Latency & Cost**: Benchmark SlateDB flush intervals, compaction costs, and conditional-PUT fencing semantics on Cloudflare R2 vs. local NVMe.
2. **Multi-Reader Isolation**: Evaluate read-only follower freshness and cache sizing for serverless/edge workers.

## Primary Citations

- [HelixDB — SlateDB Storage Architecture (Oct 21, 2026)](https://www.helix-db.com/content/alternatives/kuzu-alternatives-in-2026-embedded-graph-databases)
