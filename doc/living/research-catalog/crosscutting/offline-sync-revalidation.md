# Offline Continuity & Reconnect Revalidation

- **Status:** `Active Baseline`
- **Category:** `crosscutting`
- **Tracking Issue(s):** `#27665`, `#28175`, `#27943`, `#28443`
- **Related Entries:** [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md), [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

Local-first continuity guarantees: apps and worlds remain usable offline via explicit cached bundles, disconnected peers freeze/grey clearly, actions performed offline carry an asterisk (`*`) audit flag, and reconnects revalidate every offline step and tick against the server anchor before merging or offering rollback.

## 2. Architecture / Mechanics / Specification

- Service worker upgrade must preserve the previous playable cache generation if a replacement module fails validation or returns HTML on HTTP 200.
- Testing offline scenarios requires disconnecting the origin socket/router (not merely setting page offline, because SW fetches can bypass page offline state in Chromium — `#28175`).

## 3. State of the Art & Prior Art

Comparable to Ink & Switch local-first software principles, Linear sync engine, and Figma offline conflict reconciliation.

## 4. Related Entities for Recursive Discovery

- Service Worker atomic cache-generation swaps
- Hybrid Logical Clocks (HLC)

## Supplemental: Relevance to `developing-today/code`

- Evidence recorded in `doc/super/recovery-scale.md` (`P6`–`P10`, `doc/super/bench/shell-upgrade.mjs`).
- Cross-device private archive restoration remains open under `#27943`.
