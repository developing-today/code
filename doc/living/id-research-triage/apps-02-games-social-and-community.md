# Research-Inventory Triage — Apps Part 2: Chat, Curated Boards, Game Oracles, & Embedded Presenters

- **Snapshot commit**: `842e72beb09933678e9dfb5527f51ae56abf1851`
- **Generated (UTC)**: `2026-12-09T23:42:56Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 14 un-issued `apps` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0363`, `IDEA-0364`, `IDEA-0365`, `IDEA-0366`, `IDEA-0367`, `IDEA-0372`, `IDEA-0374`, `IDEA-0375`, `IDEA-0376`, `IDEA-0377`, `IDEA-0485`, `IDEA-0486`, `IDEA-0490`, `IDEA-0603`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21553`, `#21455`, `#21460`, `#21458`, `#2051`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (`3c6094b878`, 2026-12-30):** Core `id-core::graph`, chat-anchor, and starter-app slices tracked in Packets **A2-B**, **A2-C**, **A2-D**, **A2-E**, and deduped `#21458` have landed in `pkgs/id/`:
>
> - **Packet A2-B (`IDEA-0364`, `#2051` — partially landed):** Signed chat v1 messages (`CHAT_MESSAGE_KIND`, `ChatLinkKind`, `ChatLink` in `pkgs/id/crates/id-store/src/chat.rs`, 817 lines, `#3799`), durable typed chat anchors (`CHAT_ANCHOR_KIND`, `AnchorError`, `ObjectRef` in `pkgs/id/crates/id-store/src/chat_anchor.rs`, 1,636 lines, `#5872` / `#5870` / `#6222`), terminal anchor rendering (`render_anchor_header` in `pkgs/id/crates/id-worlds/src/chat_anchor_render.rs`, 370 lines, `#5873` §5), and graph navigation oracle tests (`pkgs/id/crates/id-events/src/local_events/chat_anchor_navigation_tests.rs`, 422 lines, `#19702`) have landed; `History::Causal` and message-level `Recent` windows (`IDEA-0363`) remain open.
> - **Packet A2-C (`IDEA-0366`, `#23192`, curated-board intake queues):** Signed, reversible board admission (`INTAKE_DOMAIN`, `INTAKE_CONTEXT`, `INTAKE_VERSION`, `MAX_URI_BYTES`, `INTAKE_PAYLOAD_PROFILE`, `IntakeAction`, `IntakeError`, `IntakeDecision`, `DecisionFields`, `IntakePolicy`, `grant_intake_role`, `revoke_intake_role`, `sign`, `verify`) has landed in `pkgs/id/crates/id-core/src/graph/board_intake.rs` (604 lines), backed by invariant oracle tests in `pkgs/id/crates/id-core/tests/board_intake.rs` (355 lines). Playable board posts with succession saves (`IDEA-0375`) remain open.
> - **Packets A2-D & A2-E (`IDEA-0365`, `IDEA-0374`, `IDEA-0372`, `IDEA-0376`, `IDEA-0377` — starter apps landed):** Multi-surface starter apps exist at `pkgs/id/apps/colony/`, `pkgs/id/apps/orbit-arcade/`, `pkgs/id/apps/mind-map/`, and `pkgs/id/apps/sketch/` (each with `app.toml`, `README.md`, `program/`, `stdio/`, and `web/`); standalone conformance oracle suites for ore conservation, tick-ordered shooting, acyclic tree convergence, and offline undo/attributed redo remain open.
> - **Deduped `#21458` / `#21460` (`IDEA-0486`, live-query graph app kinds):** The first slice defining the five graph-manipulating app kinds (`DeltaKind`, `SubscriptionSpec`, `WriteLevel`, `GraphAppKind`, `AppKindSpec`, `AppKindError`, `validate_subscription`) has landed in `pkgs/id/crates/id-core/src/graph/app_kinds.rs` (257 lines).
> - **Remaining scope:** Packets **A2-A** (`IDEA-0490`), **A2-F** (`IDEA-0367`), `IDEA-0363` under **A2-B**, `IDEA-0375` under **A2-C**, and the conformance oracle suites under **A2-D** / **A2-E** remain open.

## 1. Entry Accounting Table (14 Entries)

| Entry ID    | Tier | Disposition                             | Target Packet / Existing Issue / Reason                                                                                         |
| ----------- | ---- | --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0363` | 3    | **Clustered -> Packet A2-B**            | Causal history (`History::Causal`) and message-level `Recent` windows for chat (currently narrowing to key epochs / from-join). |
| `IDEA-0364` | 3    | **Clustered -> Packet A2-B**            | Chat v1 (`#2051`) with durable anchors (typed links and durable part selectors into other objects).                             |
| `IDEA-0365` | 3    | **Clustered -> Packet A2-D**            | Colony oracle: exact one-ore conservation under duplicate committed event delivery.                                             |
| `IDEA-0366` | 3    | **Clustered -> Packet A2-C**            | Curated-board submissions: board-scoped intake role, signed post + intake decision, reversible signed unadmit.                  |
| `IDEA-0367` | 3    | **Clustered -> Packet A2-F**            | Embedded presenter slices (ESP32 round-panel glance card, Tanmatsu AppFS, e-paper ambient cards, rotary-knob touch verbs).      |
| `IDEA-0372` | 3    | **Clustered -> Packet A2-E**            | Mind Map oracle: stable-ID acyclic tree convergence under concurrent opposing parent moves and non-reparenting cross-links.     |
| `IDEA-0374` | 3    | **Clustered -> Packet A2-D**            | Orbit Arcade oracle: tick-ordered shooting so pause/resume/frame drops never mint shots and hosts agree on first hit.           |
| `IDEA-0375` | 3    | **Clustered -> Packet A2-C**            | Playable board posts with succession saves (pinned package version, reproducible branches, attributable late-arrival forks).    |
| `IDEA-0376` | 3    | **Clustered -> Packet A2-E**            | Sketch redo as fresh attributed object (copy-own-stroke with new ID/provenance immune to delayed undo replay).                  |
| `IDEA-0377` | 3    | **Clustered -> Packet A2-E**            | Sketch offline undo of immutable strokes (exact ordered point list convergence under duplicate delivery).                       |
| `IDEA-0485` | 2    | **Deduped -> open `#21455`**            | Hidden-information games as privacy witness (poker-class) is covered by `#21455`.                                               |
| `IDEA-0486` | 2    | **Deduped -> open `#21460` / `#21458`** | Live-query apps over scoped, journaled graph subscriptions are covered by `#21460` and `#21458`.                                |
| `IDEA-0490` | 2    | **Clustered -> Packet A2-A**            | End-to-end research gatherer as the first real phase-record citizen (`IDEA-0475`).                                              |
| `IDEA-0603` | 3    | **Deduped -> open `#21553`**            | Board, dice, and real-time multiplayer arcade conformance gap games are verbatim `#21553`.                                      |

## 2. Issue-Ready Packets

### Packet A2-A: End-to-end research gatherer as first phase-record citizen

- **Proposed title**: `feat(id-apps): build end-to-end research gatherer app exercising IDEA-0475 phase records`
- **Covers**: `IDEA-0490`
- **Problem statement**: Gatherer phase records (`IDEA-0475`) need a real end-to-end reference pipeline with declared sources, graph-filed captures, and a pure summariser core.
- **Acceptance criteria**:
  1. Ship a working research gatherer emitting verified per-phase content-addressed capture records.

### Packet A2-B: Chat v1 durable anchors (`#2051`), `History::Causal`, and message-level `Recent` windows

- **Proposed title**: `feat(id-chat): implement chat v1 durable anchors (#2051), History::Causal, and message-level Recent windows`
- **Covers**: `IDEA-0364`, `IDEA-0363`
- **Problem statement**: Chat messages lack durable typed part-selector anchors into other objects (`#2051`), and `History::Causal` plus message-level `Recent` windows are deferred to epoch/from-join approximations.
- **Acceptance criteria**:
  1. Add durable chat anchor links/part selectors and implement `History::Causal` with message-count `Recent` windows.

### Packet A2-C: Curated-board intake queues/unadmit and playable board posts with succession saves

- **Proposed title**: `feat(id-boards): add curated-board intake queues with reversible unadmit and playable board posts with succession saves`
- **Covers**: `IDEA-0366`, `IDEA-0375`
- **Problem statement**: Curated boards lack signed intake queues and reversible unadmit decisions, and playable posts lack succession-save branching tests proving attributable forks on late arrivals.
- **Acceptance criteria**:
  1. Implement board-scoped intake roles/decisions/unadmit and verify playable-post succession-save branching.

### Packet A2-D: Colony ore-conservation and Orbit Arcade tick-ordered shooting oracles

- **Proposed title**: `test(id-apps): add Colony ore-conservation and Orbit Arcade tick-ordered shooting conformance oracles`
- **Covers**: `IDEA-0365`, `IDEA-0374`
- **Problem statement**: Deterministic simulation conformance needs hand-computed oracles verifying exact ore conservation under duplicate delivery (Colony) and frame-drop-invariant tick-ordered hits (Orbit Arcade).
- **Acceptance criteria**:
  1. Add automated conformance tests for both Colony and Orbit Arcade invariants.

### Packet A2-E: Mind Map acyclic tree convergence and Sketch offline undo/redo provenance oracles

- **Proposed title**: `test(id-apps): add Mind Map acyclic-tree convergence and Sketch offline-undo/attributed-redo conformance oracles`
- **Covers**: `IDEA-0372`, `IDEA-0376`, `IDEA-0377`
- **Problem statement**: Collaborative tree and vector-canvas apps need deterministic merge tests for concurrent opposing parent moves, non-reparenting cross-links, offline stroke tombstones, and attributed copy-own-stroke redo.
- **Acceptance criteria**:
  1. Add conformance tests verifying Mind Map acyclicity and Sketch offline undo/redo convergence under delayed replay.

### Packet A2-F: Embedded ESP32 / Tanmatsu / e-paper / rotary-knob presenter slices

- **Proposed title**: `feat(id-embedded): build ESP32 glance card, Tanmatsu AppFS, e-paper ambient card, and rotary-knob presenter slices`
- **Covers**: `IDEA-0367`
- **Problem statement**: Hardware-constrained embedded presenters need concrete reference slices carrying the touch/rotary verb vocabulary over the semantic surface contract.
- **Acceptance criteria**:
  1. Deliver the reference embedded presenter slices with documented resource budgets and verb mappings.

## Fleet Schedule & CI Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 1 Muse cron L298–L451, 149 table rows at `f9e2058ea9a6`; header retains 2026-11-03 baseline pending next full live recount; Surface 4 GitHub Actions schedules L732–L844 verified 98/98 across 193 `.github/workflows/*.yml` files).
- **Patch-series exchange contract**: [`doc/living/patch-series-exchange.md`](../patch-series-exchange.md).
