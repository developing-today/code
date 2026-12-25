---
created: 2026-12-20
last-modified: 2026-12-23
revision: 3
---

# Research Catalog

Living, cross-domain research section covering every game/platform, software/tool, protocol/standard, topic/concept, and crosscutting concern across `developing-today/code`.

> **Framing rule** (from [`doc/README.md`](../../README.md)): every entry describes its subject generically — its features, architecture, state of the art, strengths, and limits on its own terms — useful to any reader. Applicability to `developing-today/code` belongs only in a clearly marked `## Supplemental: Relevance to developing-today/code` section at the bottom.
>
> **Zero duplication:** canonical per-game and platform docs for the 1,214-entry ROC Arcade Catalog live in `doc/roc-arcade-program/games/` (see [`games/README.md`](games/README.md)). Dated Phase 1 research records live in `doc/2026-12-02T19-30-00Z_research_track-*/`.

## Synchronized Status Tracker & Queue

- Multi-lane tracker & queue (Lanes 1–4): [`STATUS.md`](STATUS.md)

## Template & Badge Convention

- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Status badges used in entry headers:
  - `Starter Draft — Pending Dedicated Research Run` — created when an item is discovered; filled with current known facts and cross-links.
  - `Active Baseline` — grounded in verified codebase/spec evidence; continuously enriched across exploration passes.
  - `Deep Research Complete` — verified against primary external sources, benchmarks, and prior art.

## Categories

| Category                         | Index                                                            | Current Entries                                                                                                                                                                                                                                                                                                                          |
| -------------------------------- | ---------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Games / Platforms / Systems**  | [`games/README.md`](games/README.md)                             | Pointer to canonical `doc/roc-arcade-program/games/` (1,214 unique entries + 199 tags in `#28437`)                                                                                                                                                                                                                                       |
| **Software / Tools / Libraries** | [`software-tools/README.md`](software-tools/README.md)           | 12 entries: `roc`, `iroh`, `cloudflare-workerd`, `turso-libsql`, `prosemirror`, `mcpx`, `agent-fs`, `llm-wiki`, `openfeature-otel`, `mml-webaudio-chiptune` (draft), `accesskit-aria-canvas` (draft), `wfp-dynamic-dispatch-isolation` (draft)                                                                                           |
| **Protocols / Standards**        | [`protocols-standards/README.md`](protocols-standards/README.md) | 12 entries: `id-graph-v1`, `id-run-v1`, `id-leaderboard-v1`, `id-wants-protocol`, `drive-patch-exchange-v2`, `prosemirror-collab-steps`, `webtransport-webrtc` (draft), `wasi-preview2-component-model` (draft), `hrana-sqlite-wal` (draft), `bbs-doorsys-fossil` (draft), `gopher-gemini-spartan` (draft), `quic-masque-relays` (draft) |
| **Topics / Concepts**            | [`topics-concepts/README.md`](topics-concepts/README.md)         | 9 entries: `deterministic-replay-overlays`, `multi-transport-carriers`, `signed-validators-offline-audit`, `graph-sharding-100m-to-1b`, `version-algebra-git-tags`, `crdts-vs-operational-transform` (draft), `zkvm-lockstep-replay-formats` (draft), `ecs-archetype-rollback` (draft), `content-addressed-bao-merkle` (draft)           |
| **Crosscutting Concerns**        | [`crosscutting/README.md`](crosscutting/README.md)               | `latency-ladder`, `ux-mobile-accessibility`, `security-fail-closed-jurisdictions`, `offline-sync-revalidation`, `testing-doctrine-pbt-mbt`, `declarative-cf-turso-deploy`                                                                                                                                                                |

## Change log

- r2 (2026-12-20): Added synchronized multi-lane [`STATUS.md`](STATUS.md); Lane 3 Batch 001 added deep entries (`zig`, `dynamic-linking-abi-boundaries`), refreshed `roc` to `Deep Research Complete`, and added cross-linked starter drafts (`rust`, `android-ndk-jni`, `openblas`).
- r1 (2026-12-20): Created living Research Catalog structure with template, five category indexes, and 26 initial entries grounded in verified repo state.
- r2 (2026-12-20): Wave 5 recursive exploration Passes 1 & 2 under Root Epic `#28659` — **34 total entries** (+8 starter drafts, 5 next-wave discoveries queued in `program-status-tracker/README.md`).
- r3 (2026-12-23): Pass 3 recursive exploration under `#29321` / `#28659` — **39 total entries** (+5 starter drafts: `gopher-gemini-spartan`, `quic-masque-relays`, `ecs-archetype-rollback`, `content-addressed-bao-merkle`, `wfp-dynamic-dispatch-isolation`).
  revision: 2
  | **Software / Tools / Libraries** | [`software-tools/README.md`](software-tools/README.md) | `roc` (deep), `zig` (deep), `iroh`, `cloudflare-workerd`, `turso-libsql`, `prosemirror`, `mcpx`, `rust` (draft), `android-ndk-jni` (draft), `openblas` (draft), `agent-fs` (draft), `llm-wiki` (draft), `openfeature-otel` (draft) |
  | **Topics / Concepts** | [`topics-concepts/README.md`](topics-concepts/README.md) | `dynamic-linking-abi-boundaries` (deep), `deterministic-replay-overlays`, `multi-transport-carriers`, `signed-validators-offline-audit`, `graph-sharding-100m-to-1b`, `version-algebra-git-tags` |
