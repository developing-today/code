---
slug: automerge-subduction-cloudflare-durable-objects-id
title: "Running Automerge Subduction + Keyhive 0.6 on Cloudflare Durable Objects & iroh 1.0 for id"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - automerge-3-5-keyhive-0-6-subduction-repo-3-2026.md
---

# Running `Automerge` `Subduction` + `Keyhive 0.6` on Cloudflare Durable Objects & `iroh 1.0` for `id`

## Starter Summary

Explores combining [`Automerge 3.5` + `Keyhive 0.6` + `Subduction`](automerge-3-5-keyhive-0-6-subduction-repo-3-2026.md) across Cloudflare Durable Objects (browser/edge sync) and `iroh 1.0` (desktop/mobile P2P) for `id`.

## Key Questions for `r2` Promotion

1. **Durable Objects Storage Adapter**: Evaluate SQLite-backed Durable Objects storage vs. `redb` for `Sedimentree` fragments.
2. **Author Masking & Revocation**: Design UI and sync policies around `Keyhive 0.6` `Keyline` + Automerge `#1581` author masking.

## Primary Citations

- [Automerge Blog — November '26 (`Keyhive 0.6` & `automerge-repo 3.0`)](https://automerge.org/blog/2026-november/)
