# ProseMirror Collaborative Steps Contract

- **Status:** `Active Baseline`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#28275`, `#28290`, `#26263`, `#1618`, `#26260`
- **Related Entries:** [`prosemirror.md`](../software-tools/prosemirror.md), [`offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

Protocol contract for synchronizing ProseMirror document edits as monotonically versioned step arrays with optimistic concurrency, atomic server-side schema/step validation, and authoritative rebase.

## 2. Architecture / Mechanics / Specification

- Wire frames use compact positional MessagePack arrays (`pkgs/id/crates/id-web/src/collab.rs`, `pkgs/id/web/src/collab-step-budget.ts`):
  - `[0, version, doc, mode]` (`INIT`) — server sends initial state and content mode.
  - `[1, version, steps, clientID]` (`STEPS`) — client submits a step batch at `version`.
  - `[2, steps, clientIDs]` (`UPDATE`) — server broadcasts accepted steps.
  - `[3, version]` (`ACK`) — server confirms steps applied (opcodes `4`–`11` handle `CURSOR`, `ERROR`, `CURSOR_REMOVE`, `NEW_VERSION`, `AUTH`, `AUTH_OK`, `CHECKPOINT`, and `CHECKPOINTED`).
- `Document::try_apply_steps` holds the `steps` write lock across the version check (`base_version == current_version`), full batch validation via `check_steps_in_doc` (`pkgs/id/crates/id-web/src/collab_steps.rs`), append, and version bump. Stale submissions fail with `StepsRejected::VersionMismatch`; any malformed or schema-invalid step rejects the entire batch atomically with `StepsRejected::Invalid` (zero partial persistence or broadcast).
- `collab_steps.rs` validates all 8 ProseMirror step types (`replace`, `replaceAround`, `addMark`, `removeMark`, `addNodeMark`, `removeNodeMark`, `attr`, `docAttr`) against `richSchema` (`rich`, `markdown`, `plain` modes) or `rawSchema` (`raw` mode); `media` and `binary` modes are non-editable and reject all edits.
- Enforced resource bounds: `MAX_STEPS_PER_MESSAGE = 1_000` (`collab.rs`, `collab-step-budget.ts`), `MAX_STEPS_MESSAGE_BYTES = 1024 * 1024 - 4096` (1 MiB minus 4 KiB reserve in `collab-step-budget.ts`), and `MAX_NODE_DEPTH = 128` (`collab_steps.rs`).
- On version mismatch, the client fetches intervening steps, rebases local unconfirmed steps over remote steps via `step.map()`, and retries within the per-message step and byte budgets.

## 3. State of the Art & Prior Art

Comparable to ShareDB (OT) vs Yjs/Automerge (CRDT). Strengths: compact wire payloads, strict schema preservation on every accepted step. Limits: multi-hour offline divergence can trigger complex rebase conflicts requiring user-facing conflict UX.

## 4. Related Entities for Recursive Discovery

- Automerge / Loro / Yjs CRDT libraries
- Optimistic concurrency control with Lamport clocks

## Supplemental: Relevance to `developing-today/code`

- Contract & implementation: `pkgs/id/PROSEMIRROR_STEP_CONTRACT.md` (`#28290`, `#1618`), `pkgs/id/crates/id-web/src/collab.rs`, `pkgs/id/crates/id-web/src/collab_steps.rs`, and `pkgs/id/web/src/collab-step-budget.ts` (`#26260`).
- Graph-native block persistence (`pkgs/id/crates/id-store/src/note_blocks.rs`) exists independently and is not yet wired into `collab.rs`.
- Conflict UX follow-up tracked in `#26263`; collaborator carets in `#26288`.
