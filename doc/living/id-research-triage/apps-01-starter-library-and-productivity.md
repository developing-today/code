# Research-Inventory Triage — Apps Part 1: Starter Library, Authoring Gradient, & Importers

- **Snapshot commit**: `842e72beb09933678e9dfb5527f51ae56abf1851`
- **Generated (UTC)**: `2026-12-09T23:42:56Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 15 un-issued `apps` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0362`, `IDEA-0369`, `IDEA-0370`, `IDEA-0371`, `IDEA-0452`, `IDEA-0481`, `IDEA-0484`, `IDEA-0487`, `IDEA-0489`, `IDEA-0597`, `IDEA-0599`, `IDEA-0600`, `IDEA-0601`, `IDEA-0602`, `IDEA-0604`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21551`, `#21552`, `#21458`, `#21508`, `#5845–#5848`, `#6513`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (15 Entries)

| Entry ID    | Tier | Disposition                                           | Target Packet / Existing Issue / Reason                                                                                                                           |
| ----------- | ---- | ----------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0362` | 3    | **Clustered -> Packet A1-B**                          | App task profiles (entry screen, semantic target, allowed action, input precision, alternate path, availability under refusal).                                   |
| `IDEA-0369` | 3    | **Clustered -> Packet A1-C**                          | Explicit offline working sets with local-readiness reporting and zero automatic external-effect replay on reconnect.                                              |
| `IDEA-0370` | 3    | **Clustered -> Packet A1-D**                          | Five remaining importers on one object model (Obsidian, Evernote, Logseq, Joplin, OneNote `#5845–#5848`).                                                         |
| `IDEA-0371` | 3    | **Clustered -> Packet A1-D**                          | Wire a production caller for `id-import-notion` (`#6513`).                                                                                                        |
| `IDEA-0452` | 3    | **Clustered -> Packet A1-A**                          | Starter app library as conformance suite (`partially-landed`; track remaining utility gaps alongside `#21551–#21553`).                                            |
| `IDEA-0481` | 2    | **Clustered -> Packet A1-B**                          | Explicit HyperCard five-level authoring gradient (browse, annotate, assemble, configure, program).                                                                |
| `IDEA-0484` | 2    | **Flagged: `status=open-issue` (backfill TOML link)** | Starter-library living conformance catalogue is already marked `status = "open-issue"` without an `issue` number; backfill TOML.                                  |
| `IDEA-0487` | 2    | **Flagged: `status=open-issue` (backfill TOML link)** | Curator apps (scoped creation with travelling provenance) is marked `status = "open-issue"` (also covered by `#21458`); backfill TOML.                            |
| `IDEA-0489` | 3    | **Flagged: `status=open-issue` (backfill TOML link)** | First outward-kind exemplars (`gemini-viewer` curator, `irc` reference bridge) is marked `status = "open-issue"` (see `#21458`); backfill TOML.                   |
| `IDEA-0597` | 3    | **Deduped -> open `#21458` / `#21508`**               | Namespace curation, upstream-opinion voting, and local petname manager apps are covered by `#21458` and `#21508`.                                                 |
| `IDEA-0599` | 3    | **Deduped -> open `#21458`**                          | External-system bridge app pattern (ActivityPub, ATProto, Email, RSS, Git, CalDAV) is covered by `#21458`.                                                        |
| `IDEA-0600` | 3    | **Deduped -> open `#21458`**                          | Level 6 gatherer / phase-pipeline shell apps (tournament runner, digest compiler) are covered by `#21458`.                                                        |
| `IDEA-0601` | 3    | **Deduped -> open `#21551`**                          | Starter conformance calculator family (5 apps across L1/L3/L5) is verbatim `#21551`.                                                                              |
| `IDEA-0602` | 3    | **Deduped -> open `#21552`**                          | Starter conformance calendar family (personal iCalendar + shared CRDT free/busy) is verbatim `#21552`.                                                            |
| `IDEA-0604` | 3    | **Clustered -> Packet A1-A**                          | Everyday utility gap apps beyond 42 landed apps (CRDT checklists, leased file drop, collaborative whiteboard, polls, timers, pastebin, RSS, bookmarks, contacts). |

## 2. Issue-Ready Packets

### Packet A1-A: Everyday utility gap apps completing the starter conformance suite

- **Proposed title**: `feat(id-apps): ship everyday utility gap apps (CRDT checklists, leased file drop, whiteboard, polls, timers, pastebin, RSS, bookmarks, contacts)`
- **Covers**: `IDEA-0604`, `IDEA-0452`
- **Problem statement**: While calculators (`#21551`), calendars (`#21552`), card games (`#21455`), and board/arcade games (`#21553`) have open issues, everyday utility gap apps completing the starter conformance suite lack a tracking issue.
- **Acceptance criteria**:
  1. Ship the remaining utility apps with conformance catalogue entries linking each app to the platform property it proves.

### Packet A1-B: HyperCard five-level authoring gradient and app task profiles

- **Proposed title**: `design(id-apps): specify five-level HyperCard authoring gradient and declarative app task profiles`
- **Covers**: `IDEA-0481`, `IDEA-0362`
- **Problem statement**: Users lack a smooth ramp from browse -> annotate -> assemble -> configure -> program, and app releases do not declare structured task profiles (entry screen, semantic target, allowed action, refusal degradation).
- **Acceptance criteria**:
  1. Define the 5-level authoring gradient contract and app task-profile schema validated during app packaging.

### Packet A1-C: Explicit offline working sets with non-replaying reconnect

- **Proposed title**: `feat(id-apps,id-sync): support explicit bounded offline working sets with local-readiness reporting and safe reconnect`
- **Covers**: `IDEA-0369`
- **Problem statement**: Apps cannot request a bounded authorized working set prior to disconnection or report local readiness, and reconnect must guarantee external effects are never auto-replayed.
- **Acceptance criteria**:
  1. Add working-set pre-fetch/readiness APIs and verify zero automatic external-effect replay on reintegration.

### Packet A1-D: Remaining five note importers (`#5845–#5848`) and `id-import-notion` production caller (`#6513`)

- **Proposed title**: `feat(id-import): wire id-import-notion production caller (#6513) and ship Obsidian/Evernote/Logseq/Joplin/OneNote importers (#5845-#5848)`
- **Covers**: `IDEA-0370`, `IDEA-0371`
- **Problem statement**: `id-import-notion` has no production caller (`#6513`), and the five other designed importers (Obsidian, Evernote, Logseq, Joplin, OneNote) remain unbuilt on the unified note/revision/link model.
- **Acceptance criteria**:
  1. Wire `id-import-notion` into the CLI/app import flow and implement the five remaining importers onto the shared object model.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0362` | 3 | **Clustered -> Packet A1-B** | App task profiles (entry screen, semantic target, allowed action, input precision, alternate path, availability under refusal). |
     | `IDEA-0369` | 3 | **Clustered -> Packet A1-C** | Explicit offline working sets with local-readiness reporting and zero automatic external-effect replay on reconnect. |
     | `IDEA-0370` | 3 | **Clustered -> Packet A1-D** | Five remaining importers on one object model (Obsidian, Evernote, Logseq, Joplin, OneNote `#5845–#5848`). |
     | `IDEA-0371` | 3 | **Clustered -> Packet A1-D** | Wire a production caller for `id-import-notion` (`#6513`). |
     | `IDEA-0452` | 3 | **Clustered -> Packet A1-A** | Starter app library as conformance suite (`partially-landed`; track remaining utility gaps alongside `#21551–#21553`). |
     | `IDEA-0481` | 2 | **Clustered -> Packet A1-B** | Explicit HyperCard five-level authoring gradient (browse, annotate, assemble, configure, program). |
     | `IDEA-0484` | 2 | **Flagged: `status=open-issue` (backfill TOML link)** | Starter-library living conformance catalogue is already marked `status = "open-issue"` without an `issue` number; backfill TOML. |
     | `IDEA-0487` | 2 | **Flagged: `status=open-issue` (backfill TOML link)** | Curator apps (scoped creation with travelling provenance) is marked `status = "open-issue"` (also covered by `#21458`); backfill TOML. |
     | `IDEA-0489` | 3 | **Flagged: `status=open-issue` (backfill TOML link)** | First outward-kind exemplars (`gemini-viewer` curator, `irc` reference bridge) is marked `status = "open-issue"` (see `#21458`); backfill TOML. |
     | `IDEA-0597` | 3 | **Deduped -> open `#21458` / `#21508`** | Namespace curation, upstream-opinion voting, and local petname manager apps are covered by `#21458` and `#21508`. |
     | `IDEA-0599` | 3 | **Deduped -> open `#21458`** | External-system bridge app pattern (ActivityPub, ATProto, Email, RSS, Git, CalDAV) is covered by `#21458`. |
     | `IDEA-0600` | 3 | **Deduped -> open `#21458`** | Level 6 gatherer / phase-pipeline shell apps (tournament runner, digest compiler) are covered by `#21458`. |
     | `IDEA-0601` | 3 | **Deduped -> open `#21551`** | Starter conformance calculator family (5 apps across L1/L3/L5) is verbatim `#21551`. |
     | `IDEA-0602` | 3 | **Deduped -> open `#21552`** | Starter conformance calendar family (personal iCalendar + shared CRDT free/busy) is verbatim `#21552`. |
     | `IDEA-0604` | 3 | **Clustered -> Packet A1-A** | Everyday utility gap apps beyond 42 landed apps (CRDT checklists, leased file drop, collaborative whiteboard, polls, timers, pastebin, RSS, bookmarks, contacts). |
