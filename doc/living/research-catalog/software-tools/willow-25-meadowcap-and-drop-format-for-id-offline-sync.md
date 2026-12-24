---
slug: willow-25-meadowcap-and-drop-format-for-id-offline-sync
title: "Evaluating Willow'25 Meadowcap & Drop Format for id Offline/Sneakernet Sync & Prefix Pruning"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - willow-25-meadowcap-final-confidential-sync-lcmux-and-drop-format-2026.md
---

# Evaluating `Willow'25` `Meadowcap` & `Drop Format` for `id` Offline/Sneakernet Sync & Prefix Pruning

## Starter Summary

Explores using [`Willow'25` (`Meadowcap` Final capabilities, `Drop Format` Candidate sneakernet bundles, prefix-pruning deletion)](willow-25-meadowcap-final-confidential-sync-lcmux-and-drop-format-2026.md) alongside `Iroh` for `id` scoped sync and air-gapped handoffs.

## Key Questions for `r2` Promotion

1. **Rust Crate Readiness**: Track `willow-rs` `Confidential Sync` (`LCMUX`) completion and `Drop Format` encoding size.
2. **CRDT Payload Layering**: Validate storing `Loro`/`Automerge` snapshots inside Willow entries.

## Primary Citations

- [Willow Protocol — `Willow'25` Spec Status](https://willowprotocol.org/more/changes/)
