# ProseMirror Collaborative Steps Contract

- **Status:** `Active Baseline`
- **Category:** `protocol-standard`
- **Lane:** `lane-2 (decentralization-and-protocols)`
- **Tracking Issue(s):** `#28275`, `#28290`, `#26263`, `#26288`, `#20785`
- **Related Entries:** [`prosemirror.md`](../software-tools/prosemirror.md), [`crdts-vs-operational-transform.md`](../topics-concepts/crdts-vs-operational-transform.md), [`peritext-rich-text-crdt-formatting.md`](../topics-concepts/peritext-rich-text-crdt-formatting.md), [`offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`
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

- **Current Wave 3B Contract (`#28290`, `PROSEMIRROR_STEP_CONTRACT.md`)**: Keeping `prosemirror-collab` for server-backed documents is the right pragmatic choice when strict schema invariants, compact logs, and server-enforced AuthZ are paramount.
- **Offline Conflict UX (`#26263`) & Carets (`#26288`)**: Persist unconfirmed local steps in IndexedDB with explicit offline-dirty banners, cap automatic rebase depth before surfacing a side-by-side diff/conflict modal, and route collaborator carets over an ephemeral channel mapped through `StepMap`.
- **Future P2P / Local-First Path**: If `id` requires true offline-first peer-to-peer rich-text editing across disconnected devices without a central server, evaluate **Loro** or **Automerge** (with Peritext-style mark ranges) paired with a schema-sanitizing projection layer rather than trying to bolt P2P onto `prosemirror-collab`.

## 5. Verification & Evidence Classification

- **Verified Facts**: `prosemirror-collab` requires a central ordering authority and uses `step.map()` to rebase unconfirmed steps; Yjs, Automerge, and Loro all provide ProseMirror bindings; Peritext (Ink & Switch, PACM HCI / CSCW 2022) formalizes rich-text CRDT mark-range anomalies in naive tree/text CRDTs.
- **Community Trade-Offs**: Maintainers on `discuss.prosemirror.net` and HN note that `y-prosemirror` runs at 60 fps via node identity checks, but mapping complex ProseMirror schema rules (node splitting/joining) onto CRDTs remains significantly harder than central step validation.

## 6. Primary Sources & Citations

- ProseMirror Forum, _CRDT-inspired adaptation of prosemirror-collab_ (April–May 2024): https://discuss.prosemirror.net/t/crdt-inspired-adaptation-of-prosemirror-collab/6383
- ProseMirror Forum, _How did you implement collaborative editing?_ (Oct 2024): https://discuss.prosemirror.net/t/how-did-you-implement-collaborative-editing/7794
- Hacker News Discussion, _Lies I was told about collaborative editing, Part 2: Why we don't use Yjs_ (Kevin Jahns / Joseph Gentle): https://news.ycombinator.com/item?id=47359712
- Ink & Switch, _Peritext: A CRDT for Rich-Text Collaboration_ (CSCW 2022): https://www.inkandswitch.com/peritext/

## Change log

- r1 (2026-12-20): Active baseline entry created.
- r2 (2026-12-21): Upgraded to `Deep Research Complete` in Lane 2 Batch 007 with full `prosemirror-collab` vs. CRDT bridge comparison, schema-validity vs. offline-convergence trade-offs, and `#26263`/`#26288` guidance.

## 4. Concrete Relevance to `developing-today/code`

1. **Multi-Tab & Offline Stale-Rebase Loops**: With `prosemirror-collab`, two offline browser tabs editing the same IndexedDB-cached document cannot merge locally without a server round-trip; on reconnect, long unconfirmed step queues can fail `step.map()` on deleted parent nodes, requiring a dedicated conflict-resolution UX (`#26263`).
2. **Ephemeral Presence Coupling**: Collaborator cursors and selections (`#26288`) should **never** be persisted in the durable step log; map remote cursor positions through incoming `StepMap`s over an ephemeral pub/sub channel (WebSocket awareness or `iroh-gossip`).
3. **CRDT Node-Splitting & Schema Drift**: Mapping ProseMirror's structural node-splitting (`<p>` -> `<h1>` or splitting a blockquote) onto generic XML/JSON CRDTs can cause node-ID churn or duplicated text under concurrent edits unless backed by a rich-text-aware CRDT (Peritext / Loro / Yjs `Y.XmlFragment`).

## 3. Design Trade-Offs & Failure Modes

| Dimension                   | `prosemirror-collab` (Step Rebase)                                                                                                             | CRDT Bridges (`y-prosemirror`, Automerge, Loro)                                                                                                                                                                                                |
| --------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Topology**                | Requires a single central ordering authority per document                                                                                      | Peer-to-peer / multi-tab / multi-hour offline capable without a central server                                                                                                                                                                 |
| **Schema Preservation**     | **Strict** — every accepted `Step` is validated against ProseMirror's schema (tables, block splitting/joining, nested marks)                   | **Hard** — concurrent tree/node splits and joins can produce schema-invalid states requiring view-layer repair or Peritext-style mark semantics                                                                                                |
| **Wire & Storage Overhead** | Compact JSON steps; linear version log is easy to snapshot and audit                                                                           | Larger metadata/tombstone history (significantly improved in Eg-walker / Loro / Automerge 3)                                                                                                                                                   |
| **Offline Divergence**      | Fragile over long offline windows — rebasing hours of structural edits can fail or produce surprising deletions requiring explicit conflict UX | Mathematically guaranteed convergence on reconnect, though concurrent rich-text formatting still exhibits edge-case intent anomalies (see [`peritext-rich-text-crdt-formatting.md`](../topics-concepts/peritext-rich-text-crdt-formatting.md)) |
| **Access Control**          | Straightforward server-side authorization per step batch                                                                                       | Requires cryptographic capability enforcement (e.g., Willow Meadowcap / Keyhive / MLS) for untrusted relays                                                                                                                                    |

### Comparison Against CRDT Bridges (`y-prosemirror`, `automerge`, `loro`)

### Native `prosemirror-collab` Step Contract

1. Each client tracks `{ version, unconfirmedSteps[] }` locally.
2. Client submits `{ version, clientID, steps[] }` to the central authority.
3. Server accepts **iff** `version === headVersion`, validates each step against the ProseMirror schema, appends to the canonical log, and increments `headVersion`.
4. On version mismatch (409 / stale version), the client fetches intervening remote steps `(version..headVersion]`, maps its local unconfirmed steps over the remote steps via `step.map(remoteMapping)`, rebases its local editor state, and retries.

## 2. Architecture: Native Step Rebase vs. CRDT Bridges

ProseMirror separates its document model (a strictly schema-validated tree mutated by invertible `Step` primitives) from synchronization transport. Its native `prosemirror-collab` protocol implements **centralized optimistic-concurrency rebasing** (a simplified form of OT where a single authority assigns a linear version number), while ecosystem bindings (`y-prosemirror`, `automerge-prosemirror`, `loro-prosemirror`) project ProseMirror trees onto decentralized CRDTs. Choosing between them is a fundamental architectural trade-off between **strict schema preservation** and **true offline/P2P convergence**.

## 1. Overview & Motivation

# ProseMirror Collaborative Steps Contract (`prosemirror-collab`) vs. CRDT Rich-Text Bridges

- **Status:** `Deep Research Complete`
- Contract & implementation: `pkgs/id/PROSEMIRROR_STEP_CONTRACT.md` (`#28290`, `#1618`), `pkgs/id/crates/id-web/src/collab.rs`, `pkgs/id/crates/id-web/src/collab_steps.rs`, and `pkgs/id/web/src/collab-step-budget.ts` (`#26260`).
- Graph-native block persistence (`pkgs/id/crates/id-store/src/note_blocks.rs`) exists independently and is not yet wired into `collab.rs`.
- Conflict UX follow-up tracked in `#26263`; collaborator carets in `#26288`.

---

created: 2026-12-20
last-modified: 2026-12-21
revision: 2
---
