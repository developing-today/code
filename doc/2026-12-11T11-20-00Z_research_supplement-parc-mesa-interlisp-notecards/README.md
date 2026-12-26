# Supplement — Xerox PARC Systems Lineage: Alto, Mesa/Cedar, Interlisp-D, and NoteCards

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track A record, §3.2–3.6 — [`doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`](../2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md)
- **Cells covered:** `A19`–`A21` (batch `21513-b14`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

While `21513-b7` deepened Smalltalk and Plan 9 from Track A, four other Xerox PARC systems in Track A §3.2–3.6 — **Alto**, **Mesa/Cedar**, **Interlisp-D (Medley)**, and **NoteCards** — contribute distinct architectural patterns that directly inform ID's typed host interfaces, live inspection/undo history, and typed hypertext graph model.

## 2. Alto & Mesa/Cedar — typed interfaces and safe systems evolution

- **Xerox Alto (1973, source S5):** Paired a personal bitmapped display, mouse, and Ethernet LAN with shared file and print servers — pioneering the local-first workstation + peer LAN model rather than dumb timesharing terminals.
- **Mesa (source S2):** Introduced strict separation between **`DEFINITIONS` modules** (compiled interface signatures with version timestamps) and **`PROGRAM` modules** (implementations), catching interface drift at link time rather than runtime, alongside language-level **monitors** and condition variables for structured concurrency.
- **Cedar (source S3):** Extended Mesa with **safe memory management (garbage collection)** alongside explicit `UNSAFE` escape hatches for low-level drivers, plus a live interactive programming environment (the Cedar Viewer system) with dynamic module loading.
- **Lesson for ID:** ID's Roc-vs-Rust host split directly echoes Cedar's safe-by-default app language paired with an explicit audited host boundary. Adopting Mesa-style content-addressed interface digests on host ABI boundaries (`#22397`) prevents silent version mismatch when worlds run across heterogeneous shells.

## 3. Interlisp-D (Medley) — live inspection, history lists, and image hazards

**Interlisp-D** (maintained today as Medley Interlisp, source S1) pushed live, inspectable computing further than almost any other environment:

- **First-class session history & undo (`Programmer's Assistant`):** Every evaluated command was logged in a navigable history list that users could `UNDO`, `REDO`, or `FIX` interactively without losing session state (source S1). For ID, this maps directly onto Track B's append-only world journals and Track I's time-travel debugging (`IDEA-0456`).
- **Structure editing & `Masterscope`:** Instead of treating source code as opaque flat text, Interlisp indexed call graphs, cross-references, and live data structures continuously in memory.
- **The image-persistence hazard:** Like Smalltalk, saving an entire mutable RAM image (`sysout`) made reproducing a clean build from source notoriously hard once ad-hoc patches accumulated. **Inference for ID:** Capture live-authoring edits as replayable, content-addressed journal/graph patches rather than opaque memory dumps.

## 4. NoteCards — typed hypertext graphs and FileBoxes

**NoteCards** (PARC, 1984–1988, source S4) modeled knowledge work as a **semantic network** of typed cards (Text, Sketch, Graph, Browser) connected by **typed, directional links** and organized into hierarchical **FileBoxes** (cards that contain links to other cards):

- **Browser cards as live graph views:** A NoteCards Browser card rendered a live topological diagram of a subgraph (filtered by link types) that users could click to open or re-link nodes directly (source S4).
- **Direct fit for ID:** ID's graph layer (`Track C`) + starter apps (`Track F`) share NoteCards' core premise: every note, board, or world object is a typed graph node connected by typed edges, and different apps are live views/editors over the same underlying graph rather than siloed file formats.

## 5. PARC Evaluation Summary for ID

| PARC System          | Core Pattern                                              | Adopt / Reject for ID                                               |
| -------------------- | --------------------------------------------------------- | ------------------------------------------------------------------- |
| Alto (S5)            | Local-first workstation + peer LAN services               | **Adopt** — mirrors ID Shape A (`iroh` P2P)                         |
| Mesa / Cedar (S2–S3) | Compiled interface contracts + safe/unsafe split          | **Adopt** — typed host ABI + capability-confined apps               |
| Interlisp-D (S1)     | First-class command history & live inspection             | **Adopt** history/replay; **Reject** opaque mutable `sysout` images |
| NoteCards (S4)       | Typed nodes, directional typed links, live graph browsers | **Adopt** — foundational UX pattern for ID's graph explorer         |

## 6. Verified Primary Sources

- **S1:** Interlisp Project, _Medley Interlisp (Interlisp-D Historical & Live Environment)_ — <https://interlisp.org/>
- **S2:** Wikipedia, _Mesa (programming language)_ — <https://en.wikipedia.org/wiki/Mesa_(programming_language)>
- **S3:** Wikipedia, _Cedar (programming language)_ — <https://en.wikipedia.org/wiki/Cedar_(programming_language)>
- **S4:** Wikipedia, _NoteCards (PARC Hypertext System)_ — <https://en.wikipedia.org/wiki/NoteCards>
- **S5:** Wikipedia, _Xerox Alto_ — <https://en.wikipedia.org/wiki/Xerox_Alto>
  | PARC System | Core Pattern | Adopt / Reject for ID |
  |---|---|---|
  | Alto (S5) | Local-first workstation + peer LAN services | **Adopt** — mirrors ID Shape A (`iroh` P2P) |
  | Mesa / Cedar (S2–S3) | Compiled interface contracts + safe/unsafe split | **Adopt** — typed host ABI + capability-confined apps |
  | Interlisp-D (S1) | First-class command history & live inspection | **Adopt** history/replay; **Reject** opaque mutable `sysout` images |
  | NoteCards (S4) | Typed nodes, directional typed links, live graph browsers | **Adopt** — foundational UX pattern for ID's graph explorer |
- **S1:** Interlisp Project, _Medley Interlisp (Interlisp-D Historical & Live Environment)_ — <https://interlisp.org/>
- **S2:** Wikipedia, _Mesa (programming language)_ — <https://en.wikipedia.org/wiki/Mesa_(programming_language)>
- **S3:** Wikipedia, _Cedar (programming language)_ — <https://en.wikipedia.org/wiki/Cedar_(programming_language)>
- **S4:** Wikipedia, _NoteCards (PARC Hypertext System)_ — <https://en.wikipedia.org/wiki/NoteCards>
- **S5:** Wikipedia, _Xerox Alto_ — <https://en.wikipedia.org/wiki/Xerox_Alto>
