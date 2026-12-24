---
slug: loro-shallow-snapshots-and-movable-trees-vs-automerge-for-id
title: "Comparing Loro 1.x (Shallow Snapshots & Movable Trees) vs. Automerge 3.5 (Keyhive & Subduction) for id"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - loro-1x-crdt-shallow-snapshots-fugue-movable-trees-and-time-travel-2026.md
---

# Comparing `Loro 1.x` (Shallow Snapshots & Movable Trees) vs. `Automerge 3.5` (`Keyhive` & `Subduction`) for `id`

## Starter Summary

Weighs [`Loro 1.x`'s cycle-free Movable Tree and `70–90%` smaller Shallow Snapshots](loro-1x-crdt-shallow-snapshots-fugue-movable-trees-and-time-travel-2026.md) against `Automerge 3.5`'s turnkey `Keyhive`/`Subduction` sync-and-auth ecosystem for `id`.

## Key Questions for `r2` Promotion

1. **Sync Stack Maturity**: Compare wiring `Loro` over `Iroh`/`p2panda-net` vs. using `Automerge` + `Samod`/`subduction_hyper`.
2. **Redaction Workflow**: Test `Loro` shallow-snapshot PII purging on a 10K-edit document.

## Primary Citations

- [Loro Docs — Shallow Snapshots (Oct 22, 2026)](https://loro.dev/docs/concepts/shallow_snapshots)
