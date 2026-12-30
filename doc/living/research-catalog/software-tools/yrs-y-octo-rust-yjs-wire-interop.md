---
slug: yrs-y-octo-rust-yjs-wire-interop
title: "yrs (y-crdt) vs. y-octo: Rust Native Yjs Wire-Format Interop for id & Android (ykt)"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - yjs-v14-yrs-y-crdt-vs-loro-automerge-2026.md
---

# `yrs` (`y-crdt`) vs. `y-octo`: Rust Native Yjs Wire-Format Interop for `id` & Android (`ykt`)

## Starter Summary

Compares the two Rust Yjs wire-compatible implementations linked from [Yjs `v14`](yjs-v14-yrs-y-crdt-vs-loro-automerge-2026.md)—**`y-crdt` (`yrs`)** and AFFiNE's **`y-octo`**—for Rust server persistence and native Android (`ykt`) sync.

## Key Questions for `r2` Promotion

1. **Wire Compatibility with Yjs `v14`**: Verify `yrs` and `y-octo` binary update/state-vector compatibility against Yjs `v14` RCs.
2. **Android 16 KB Page-Size & UniFFI**: Audit `ykt` / `yffi` native `.so` build ergonomics inside Nix flakes.

## Primary Citations

- [GitHub — `yjs/yjs` Language Ports](https://github.com/yjs/yjs)
