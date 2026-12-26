# Supplement — HyperCard, OpenDoc, Croquet TeaTime, Inform/Twine, and Everyday Utility Authoring

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track A §5.1–5.3 & §5.7 + Track F §2.2–2.4 & §4.1 — [`doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md`](../2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md)
- **Cells covered:** `F10`–`F12` (batch `21513-b11`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track A §5.1–5.3 and §5.7 flag four non-web authoring lineages — **HyperCard**, **OpenDoc**, **Croquet/Open Cobalt**, and **Inform/Twine** — while Track F §2 and §4 define ID's starter conformance library (calculators, calendars, classic games, and everyday utilities). Connecting those four lineages directly to ID's app-authoring contract clarifies why end-user programmability succeeds or fails, how deterministic multiplayer simulation avoids state drift, and how portable semantic I/O lets one world run identically across CLI, TUI, GUI, and web shells.

## 2. HyperCard & OpenDoc — progressive authoring vs. compound-part complexity

### HyperCard (Bill Atkinson, 1987, source S1)

HyperCard enabled millions of non-programmers to build personal utilities (address books, calculators, planners, hypertext adventures) through two structural choices:

- **Five-tier User Level progression:** Users could move smoothly from _Browsing_ -> _Typing_ -> _Painting_ -> _Authoring_ -> _Scripting_ (`HyperTalk`) without switching tools or recompiling a project (source S1).
- **Predictable message-passing hierarchy:** Events bubbled deterministically from `button/field` -> `card` -> `background` -> `stack` -> `Home` -> `HyperCard`. Any user could inspect a button's script in place, copy it, and adapt it.
- **Where HyperCard hit walls:** Single-file binary stacks lacked concurrent multi-user sync, structured relational/graph queries, and sandboxed sharing over untrusted networks. **Inference for ID:** Preserving HyperCard's low-friction "inspect -> remix -> run" ladder on top of ID's content-addressed, capability-sandboxed graph gives users safe live authoring without binary lock-in.

### OpenDoc (Apple / CI Labs, 1992–1997, source S2)

OpenDoc replaced monolithic applications with **compound documents** composed of embedded **Part Editors** sharing a single Bento storage container and cooperative UI frame negotiation (source S2).

- **Why OpenDoc failed in production:** Shared-process part loading caused memory bloat, fragile ABI coupling across vendors, and crash propagation when one embedded part faulted.
- **Lesson for ID compound parts (`doc/2026-12-09T22-00-00Z_design_id-compound-part-lifecycle/`):** Compound views in ID must isolate each embedded app part behind a narrow message/render-tree boundary (never shared mutable memory) with explicit host-enforced resource budgets.

## 3. Croquet & TeaTime — deterministic replicated computation

The **Croquet Project** (source S3, S4) introduced **TeaTime**, a replicated-computation architecture where every participating peer runs an identical deterministic virtual machine (island) and only **timestamped input messages** are sent through a lightweight **reflector** (heartbeat server) rather than full world-state snapshots:

- **Deterministic bit-exactness:** Because the reflector never executes application logic — it only orders and timestamps external messages — bandwidth stays tiny and hosting costs scale linearly with message rate rather than simulation complexity (sources S3–S4).
- **The determinism discipline:** Any source of non-determinism (wall-clock reads, unseeded PRNGs, floating-point platform divergence, hash-map iteration order) silently forks peer islands.
- **Direct fit for ID:** ID's pure Roc/WASM state reducers + append-only event journals already embody the TeaTime model. Explicitly banning ambient clocks/PRNGs in pure apps (Track G) and verifying periodic state-hash checkpoints lets ID hubs act as lightweight reflectors for deterministic games and collaborative utilities.

## 4. Inform 7, Twine & Glk — portable semantic I/O for multi-shell worlds

Interactive-fiction toolchains solved "write once, render cleanly across terminal, screen-reader, desktop, and web" decades before modern responsive UI frameworks:

- **Inform 7 (sources S5–S6)** compiles natural-language world rules into portable virtual-machine bytecode (`Glulx` / `Z-machine`) with zero assumptions about pixel coordinates.
- **Glk (Andrew Plotkin, source S7)** defines a clean **portable semantic I/O layer** (text buffers, text grids, hyperlinks, styled hints, timers, and save-file streams) so the exact same story binary runs natively in a blind-accessible terminal, a desktop GUI, or a browser interpreter.
- **Twine (sources S8–S9)** lowers authoring friction to visual node-and-link passage graphs compiled to self-contained HTML, proving that graph-structured authoring surfaces dramatically expand who builds interactive worlds.
- **Implication for ID shells:** Treating ID's semantic UI output (structured text, tables, action choices, forms) as the primary contract — analogous to Glk — ensures every starter utility and text/turn-based game works across `id-cli`, `id-tui`, `id-native-shell`, and `id-web` without per-shell rewrites.

## 5. Everyday utility conformance trap — iCalendar (`RFC 5545`) recurrence edge cases

Track F §2.3 specifies a two-app Calendar conformance family (`cal-personal` and `cal-shared`), and recent repo issues (e.g., `#22399`, `RDATE` imports silently discarding occurrences) highlight why **RFC 5545** (source S10) is a prime conformance stress test:

- **Recurrence sets are a union minus exclusions:** An event's effective instance set is $(DTSTART \cup RRULE \cup RDATE) \setminus EXDATE$, evaluated in the event's `TZID` across DST transitions (source S10).
- **Conformance checklist for ID calendar apps:** Every calendar conformance suite should include golden test vectors for (1) multi-value `RDATE` lists, (2) `EXDATE` matching floating vs. `TZID`-qualified timestamps, (3) `BYSETPOS` and leap-day (`Feb 29`) `RRULE`s, and (4) `RECURRENCE-ID` single-instance overrides.

## 6. Verified Primary Sources

- **S1:** Wikipedia, _HyperCard_ (architecture, message hierarchy, and user levels) — <https://en.wikipedia.org/wiki/HyperCard>
- **S2:** Wikipedia, _OpenDoc_ (compound document part architecture and Bento storage) — <https://en.wikipedia.org/wiki/OpenDoc>
- **S3:** Wikipedia, _Croquet Project_ (TeaTime replicated computation architecture) — <https://en.wikipedia.org/wiki/Croquet_Project>
- **S4:** Croquet Corporation, _Croquet Official Repository_ — <https://github.com/croquet/croquet>
- **S5:** Graham Nelson, _Inform 7 Official Website_ — <https://ganelson.github.io/inform-website/>
- **S6:** Graham Nelson, _Inform 7 Source Repository_ — <https://github.com/ganelson/inform>
- **S7:** Andrew Plotkin, _Glk: A Portable Interface Standard for Interactive Fiction_ — <https://www.eblong.com/zarf/glk/>
- **S8:** Interactive Fiction Technology Foundation, _Twine Official Site_ — <https://twinery.org/>
- **S9:** Chris Klimas, _Twine 2 Source Repository_ — <https://github.com/klembot/twinejs>
- **S10:** IETF, _RFC 5545: Internet Calendaring and Scheduling Core Object Specification (iCalendar)_ — <https://www.rfc-editor.org/info/rfc5545/>
- **Five-tier User Level progression:** Users could move smoothly from _Browsing_ -> _Typing_ -> _Painting_ -> _Authoring_ -> _Scripting_ (`HyperTalk`) without switching tools or recompiling a project (source S1).
- **S1:** Wikipedia, _HyperCard_ (architecture, message hierarchy, and user levels) — <https://en.wikipedia.org/wiki/HyperCard>
- **S2:** Wikipedia, _OpenDoc_ (compound document part architecture and Bento storage) — <https://en.wikipedia.org/wiki/OpenDoc>
- **S3:** Wikipedia, _Croquet Project_ (TeaTime replicated computation architecture) — <https://en.wikipedia.org/wiki/Croquet_Project>
- **S4:** Croquet Corporation, _Croquet Official Repository_ — <https://github.com/croquet/croquet>
- **S5:** Graham Nelson, _Inform 7 Official Website_ — <https://ganelson.github.io/inform-website/>
- **S6:** Graham Nelson, _Inform 7 Source Repository_ — <https://github.com/ganelson/inform>
- **S7:** Andrew Plotkin, _Glk: A Portable Interface Standard for Interactive Fiction_ — <https://www.eblong.com/zarf/glk/>
- **S8:** Interactive Fiction Technology Foundation, _Twine Official Site_ — <https://twinery.org/>
- **S9:** Chris Klimas, _Twine 2 Source Repository_ — <https://github.com/klembot/twinejs>
- **S10:** IETF, _RFC 5545: Internet Calendaring and Scheduling Core Object Specification (iCalendar)_ — <https://www.rfc-editor.org/info/rfc5545/>
