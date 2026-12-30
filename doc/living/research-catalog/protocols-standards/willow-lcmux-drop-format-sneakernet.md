---
slug: willow-lcmux-drop-format-sneakernet
title: "Willow LCMUX Multiplexing & Drop Format for Offline and Sneakernet Sync"
category: protocols-standards
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - willow-protocol-meadowcap-final-2025-2026.md
---

# Willow LCMUX Multiplexing & Drop Format for Offline and Sneakernet Sync

## Starter Summary

Extracted from [Willow's Confidential Sync](willow-protocol-meadowcap-final-2025-2026.md) in October 2025, **LCMUX** provides a standalone logical-channel multiplexing protocol, while **Drop Format** (Candidate status) defines a compact, verifiable offline encoding for delivering Willow entries (including payload-less metadata entries) over sneakernet, USB, QR/local links, or sporadically connected networks.

## Key Questions for `r2` Promotion

1. **LCMUX vs. QUIC Streams**: When should a Rust/Wasm app use LCMUX over a single byte stream (e.g., WebSocket or BLE) vs. native QUIC streams?
2. **Drop Format Security & Size**: How does Drop Format authenticate capabilities (`Meadowcap`) offline, and what is the byte overhead for small game/config drops?

## Primary Citations

- [Willow Protocol — News, Improvements & Necessary Changes (Oct 26, 2025)](https://willowprotocol.org/more/changes/)
