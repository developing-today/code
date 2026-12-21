# Amendment to the #5831 navigation decision: group chat anchors in the graph

**Status:** Recorded amendment to the [#5831 navigation decision](https://github.com/developing-today/code/issues/5831#issuecomment-6719944526), filed for [#19605](https://github.com/developing-today/code/issues/19605) under [#7612](https://github.com/developing-today/code/issues/7612). Design only: no runtime projection is changed by this record. The #5831 decision states that a relationship that cannot be named with a v1 edge type is not traversable until the type is added by a recorded amendment; this is that amendment for chat anchors.

## Grounding (settled inputs, not re-decided)

- #5831 already gives `ChatThread` a v1 node kind (`chat-thread`) but names no production source or endpoint relation for chat anchors, and its v1 edge vocabulary has no lossless home for the anchor relations.
- Chat v1 ([#2051](https://github.com/developing-today/code/issues/2051)) makes a channel's group ID its canonical identity; thread behaviour hangs off that identity, not off a second thread entity.
- `pkgs/id/crates/id-store/src/chat_anchor.rs` folds signed `chat.anchor.v1` events into conversation links with relation vocabulary `about`, `anchored-to-part`, `derived-from`, `talk-for` ([#5870](https://github.com/developing-today/code/issues/5870)). The fold is a function of the event set alone: delivery order does not matter, duplicate delivery is idempotent, and concurrent maximal mutations are preserved as a visible `Disputed` state instead of being silently resolved; event-ID order only makes presentation deterministic. `talk-for` folds separately: the first valid binding for an object is canonical, and a later binding from another conversation makes the object visibly `Disputed`.
- A part anchor is by-reference only: a `PartAnchor` pins an object revision (hash) plus a `PartSelector` in the #5870 `pa1` fragment form (range, block, or region). An anchor never embeds object content, a preview, or a capability. Only `anchored-to-part` requires a part anchor.

## Amendment decisions

### A1 — Thread node identity and order

A `chat-thread` node is keyed by the existing channel group ID: the node's navigation ID is the #5831 navigation ID for kind `chat-thread` over that group ID. No second thread ID is minted, and a talk page is not a separate node kind — a talk page is a `chat-thread` node carrying a `talk-for` edge (A2). Node order follows #5831 Decision 4 unchanged: the deterministic `(created_at, id)` total order, where a thread node's `created_at` is the earliest record time the projection holds for that group in the snapshot and `id` is the canonical node ID as tie-break.

### A2 — Relation mapping (lossless; no flattening)

| Signed anchor relation | Graph representation                                                                                                                                                                                                                                                   |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `about`                | New edge type **`discusses`**: `chat-thread` → object. The v1 `references` type is note-sourced and `mentions` would erase the distinction between discussing an object and anchoring to a part of it, so neither is reused.                                           |
| `anchored-to-part`     | The v1 **`anchored-to`** edge type, extended by this amendment to a `chat-thread` source. The edge carries the `PartAnchor` verbatim: the pinned revision hash and the exact `pa1` selector string. It is never resolved to, or replaced by, a whole-object reference. |
| `derived-from`         | New edge type **`derived-from`**: `chat-thread` → the addressable chat object the conversation was forked or spun out of. This is not `forked-from`, which is object-to-object lineage under #5833; the two are never interchanged.                                    |
| `talk-for`             | New edge type **`talk-for`**: `chat-thread` → object, emitted only for a canonical (non-disputed) talk-page binding.                                                                                                                                                   |

No signed anchor relation is dropped, merged into another, or recast as a generic `mentions` edge. The signed-event meanings of #2051/#5870 do not change; this amendment names graph representations only.

### A3 — How a disputed fold appears

- A link in `LinkState::Disputed` is projected as one edge record per concurrent maximal candidate target, each record carrying the disputed marker; no candidate is promoted over another. Candidate presentation order is the fold's deterministic event-ID order, which is presentation only and implies no preference.
- An object whose talk-page binding is `TalkBindingState::Disputed` gets **no** `talk-for` edge. Its `threads-for-object` result lists each candidate thread with the disputed marker instead.
- Causally superseded (retracted) mutations are not projected at all: the projection source is the fold state, never the raw event history.

### A4 — Visibility and cursor-page revalidation

- A `chat-thread` node is visible only to callers on the group's current roster. A non-member receives no node, no edges, and no count, placeholder, or ordering marker that would disclose the thread's existence.
- Each object endpoint must independently pass the caller's existing read predicate. An edge to an unreadable object is omitted entirely, without exposing the object's identifier through the missing edge. A part anchor whose pinned revision or selected part is unreadable to the caller is omitted the same way — never replaced by an edge to the object's current revision.
- Visibility is revalidated on every cursor resume against current authority — roster membership and endpoint read predicates as they stand at resume time, per the #5821/#6622 cursor contract the #5831 decision consumes. No privilege is cached in a cursor. A caller removed from the roster mid-walk receives no further thread results; an endpoint that becomes unreadable drops its edges from later pages. Within a single operation call, the walk still reads one store snapshot (#5831 Decision 4).

### A5 — Inside and outside the v1 graph

Becomes graph: `chat-thread` nodes (A1); `discusses`, extended `anchored-to` with its verbatim part anchor, `derived-from`, and canonical `talk-for` edges (A2); disputed candidate records as marked in A3.

Stays outside v1: the individual anchor events and their causal history (fold input, not graph); retracted links; any part content, preview, or capability (anchors are by-reference only); a disputed talk-for as a canonical edge; anchor relations pointing at objects the caller cannot read.

## Acceptance mapping (#19605)

- Stable thread node ID/order: A1. Representation of each existing anchor relation: A2. Disputed fold appearance: A3. Caller-visibility revalidation for cursor pages: A4. What becomes a node/edge and what remains outside the v1 graph, with no-leak behaviour for non-members and unreadable objects: A5 + A4.
- Non-change: #2051/#5870 signed-event meanings, the #5677 parent decisions, and the #5821/#6622 pagination contract are untouched.
- Implementation is a separate follow-up issue, filed with this record and linked to #7612; runtime projection lands only after this amendment.

<!-- agent-note:v1 agent=muse lane=0952-H state=done issue=19605 -->
