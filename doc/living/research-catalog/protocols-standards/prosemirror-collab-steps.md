# ProseMirror Collaborative Steps Contract

- **Status:** `Active Baseline`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#28275`, `#28290`, `#26263`
- **Related Entries:** [`prosemirror.md`](../software-tools/prosemirror.md), [`offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

Protocol contract for synchronizing ProseMirror document edits as monotonically versioned step arrays with optimistic concurrency and authoritative rebase.

## 2. Architecture / Mechanics / Specification

- Clients submit `{ version, clientID, steps[] }`.
- Server accepts iff `version === headVersion`, appending steps and incrementing `headVersion`.
- On version mismatch, client fetches intervening steps, transforms local unconfirmed steps over remote steps via `step.map()`, and retries.

## 3. State of the Art & Prior Art

Comparable to ShareDB (OT) vs Yjs/Automerge (CRDT). Strengths: compact wire payloads, strict schema preservation on every accepted step. Limits: multi-hour offline divergence can trigger complex rebase conflicts requiring user-facing conflict UX.

## 4. Related Entities for Recursive Discovery

- Automerge / Loro / Yjs CRDT libraries
- Optimistic concurrency control with Lamport clocks

## Supplemental: Relevance to `developing-today/code`

- Synced in Wave 3B (`#28290`, `PROSEMIRROR_STEP_CONTRACT.md`).
- Conflict UX follow-up tracked in `#26263`; collaborator carets in `#26288`.
