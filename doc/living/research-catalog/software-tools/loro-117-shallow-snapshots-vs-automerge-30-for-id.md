---
slug: loro-117-shallow-snapshots-vs-automerge-30-for-id
title: "Benchmarking Loro 1.17 Shallow Snapshots vs. Automerge 3.0 for id Collaborative Documents"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - loro-crdt-117-eg-walker-shallow-snapshots-and-pending-updates-export-2026.md
---

# Benchmarking `Loro 1.17` Shallow Snapshots vs. `Automerge 3.0` for `id` Collaborative Documents

## Starter Summary

Benchmarks [`Loro` (`loro-crdt@1.17.0` `Eg-walker` + `70–90%` smaller shallow snapshots)](loro-crdt-117-eg-walker-shallow-snapshots-and-pending-updates-export-2026.md) against `Automerge 3.0` for `id` text/tree editing, mobile RAM, and GDPR/PII redaction.

## Key Questions for `r2` Promotion

1. **Wasm & Memory Footprint**: Compare `loro-crdt@1.17.0` vs. `loro.js@0.4.0` vs. `Automerge 3.0` on large multi-author docs.
2. **Shallow Trim Protocol**: Design a safe multi-device frontier check before trimming history.

## Primary Citations

- [`Loro` Docs — Shallow Snapshots (Oct 22, 2026)](https://loro.dev/docs/concepts/shallow_snapshots)
