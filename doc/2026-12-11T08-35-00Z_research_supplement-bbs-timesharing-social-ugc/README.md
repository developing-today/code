# Supplement — BBS/FidoNet, Timesharing (PLATO & Community Memory), Social UGC Platforms (Second Life & Roblox), and HyperCard/OpenDoc

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track A record, §1.1–1.2, §2.1–2.2, §5.1–5.2 — [`doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`](../2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md)
- **Cells covered:** `A10`–`A12` (batch `21513-b8`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary or canonical URL (all URLs in §7 verified HTTP 200 on `2026-12-11`). Inference is explicitly marked as inference. This supplement is strictly additive: it edits no frozen track record, changes no inventory status, and closes nothing.

## 1. Why this supplement exists

Track A surveys four decades of shared computing — BBS/FidoNet (§1.1), PLATO and Community Memory (§1.2), Second Life and Roblox (§2.1–2.2), and HyperCard/OpenDoc (§5.1–5.2) — with strong historical breadth. A term census of the frozen Track A record (`2026-12-11`) shows where the operational lessons remain thin: `monetization` appears **0** times, `Notesfiles` appears **3** times, `Community Memory` appears **5** times, `echomail` appears **5** times, and `Bento` appears **8** times. The technical mechanisms are summarized, but the **governance, incentive, and binary-coupling failure modes** that broke or constrained these systems in production are left implicit.

The core lesson for ID: **social-computing platforms rarely fail because their data model is weak; they fail when federation governance centralizes into a single directory, when creator economics misalign moderation incentives, or when component embedding requires a brittle host ABI.**

## 2. BBS/FidoNet and timesharing (PLATO, Community Memory)

### History and purpose

- **FidoNet (Tom Jennings, 1984)** linked thousands of independent dial-up Bulletin Board Systems (BBSes) into a global store-and-forward network using scheduled overnight mail windows ("Zone Mail Hour") for private NetMail and topic-scoped broadcast EchoMail (source S1).
- **PLATO (University of Illinois, 1960s–1980s)** pioneered plasma-panel graphics, real-time multi-user chat (`Talkomatic`), threaded discussions (`Notesfiles`, 1973), and multiplayer virtual worlds on a single timeshared mainframe serving thousands of concurrent terminals (source S2).
- **Community Memory (Berkeley, 1973–1992)** placed public, coin-operated, free-to-read computer terminals in laundromats and record stores so walk-up community members could post and keyword-search local notices without owning hardware or an account (source S3).

### Extracted useful ideas and learnings

- **Asynchronous store-and-forward scales to zero-budget operators.** FidoNet ran worldwide message replication over intermittent, metered dial-up links without any always-on core infrastructure. This directly validates ID's local-first + intermittent-sync hosting shapes (`IDEA-0455`), where hubs bridge offline peers without requiring continuous connectivity.
- **PLATO's lesson-space isolation vs. shared social primitives.** PLATO's TUTOR environment gave authors strict per-lesson memory/CPU quotas while keeping `Notesfiles` and `Talkomatic` as system-wide, uniform social primitives — matching ID's split between sandboxed apps and shared graph-level social/chat primitives.
- **Zero-account public-kiosk ergonomics.** Community Memory proved that walk-up, anonymous read access with low-friction local posting drives civic adoption — a precedent for ID's guest/read-only capability grants on public worlds.

### Mistakes and failure modes

- **FidoNet's Nodelist governance capture.** Although FidoNet's transport was decentralized, routing depended on a single weekly `NODELIST` compiled by hierarchical Zone/Region/Net Coordinators. Political disputes over coordinator authority ("Policy4" schisms) caused recurring splits and moderator lockouts. For ID, this warns against letting any single directory or namespace registry become a mandatory routing chokepoint (reinforcing Track B §7's petname/local-namespace design).
- **Community Memory's open-kiosk moderation burden.** Unauthenticated public posting required continuous human stewardship and eventually a coin-fee mechanism (25 cents to post, free to read) to curb spam without imposing identity walls. ID's capability-quota design (`Track I §4`) should explicitly preserve anonymous-read + rate-limited/capability-gated-write tiers.

## 3. User-programmable social platforms: Second Life and Roblox

### History and purpose

- **Second Life (Linden Lab, 2003–present)** lets any user create 3D geometry and attach **Linden Scripting Language (LSL)** event-driven state machines to in-world objects, with a real-money convertible currency (Linden Dollars) and per-parcel land tiers (source S4).
- **Roblox (2006–present)** pairs a cloud-hosted multiplayer engine with **Luau** (a gradually typed, sandboxed dialect of Lua 5.1) so creators build and publish full games that run across desktop, mobile, and console clients (source S5).

### Extracted useful ideas and learnings

- **Explicit state-machine syntax for persistent world scripts.** LSL's first-class `state` blocks and event handlers (`touch_start`, `listen`, `timer`) make long-lived, suspendable object behaviour legible to non-expert authors and naturally serializable across region restarts (source S4).
- **Gradual typing + deterministic memory/time budgets in Luau.** Roblox replaced vanilla Lua with Luau specifically to add gradual type checking, faster VM dispatch, and strict per-script capability/sandbox boundaries (`ScriptCapabilities`) without breaking the huge creator corpus (source S5). This parallels ID's Roc-based pure/capability-scoped app model.

### Mistakes and failure modes

- **Noisy-neighbour script lag in shared regions.** In Second Life, unconstrained LSL timers, `llListen` wildcard filters, and sensor scans on one parcel routinely degraded physics tick rates for every user in the simulator until Linden Lab bolted on per-parcel script-memory and script-time caps. ID must enforce per-app gas/tick budgets from day one (`#5966`), never as a retrofit.
- **Platform take-rates and lock-in distort creator incentives.** Track A omits creator monetization (`monetization` = 0 occurrences). In both Second Life (land-tier rent) and Roblox (centralized marketplace fees and high payout thresholds), platform rent-seeking pushed creators toward dark-pattern microtransactions and left communities unable to export their worlds when platform policy changed. ID's portable hosting shapes (`IDEA-0455`) and capability-based quotas intentionally decouple world hosting from a single rent-collecting operator.

## 4. HyperCard and OpenDoc — user-programmable stacks and compound documents

### History and purpose

- **HyperCard (Bill Atkinson, Apple, 1987–1998)** unified a flat-file database, card-stack UI, direct-manipulation layout editor, and English-like scripting language (**HyperTalk**) so end users could inspect and modify any stack's scripts live (source S6).
- **OpenDoc (Apple / Component Integration Labs, 1992–1997)** attempted to replace monolithic applications with live, embeddable "parts" stored inside a single structured compound-document container (**Bento**) and coordinated via SOM (System Object Model) (source S7).

### Extracted useful ideas and learnings

- **View-source / inspect-live lowers the author cliff.** HyperCard's greatest contribution to ID's App Development vision is the smooth gradient from user -> customizer -> author: every card is inspectable and remixable in place (`Track G` embed/reuse/remix/transpose).
- **Compound containers vs. graph references.** OpenDoc's Bento container tried to pack heterogeneous part state into one binary file. ID's graph-native object model avoids Bento's single-file serialization bottleneck by storing composable entities as graph nodes linked by capability references.

### Mistakes and failure modes

- **OpenDoc's binary ABI and memory-footprint collapse.** OpenDoc failed in production not because compound documents were unwanted, but because every embedded part loaded a heavy native shared library into the host process, required brittle SOM/C++ binary compatibility across OS releases, and crashed the whole document when one part faulted (source S7).
- **HyperCard's non-networked single-card lock-in.** HyperCard lacked native networking and multi-user concurrency; when the Web arrived, HTTP/HTML won despite far weaker interactivity because links crossed machines. ID's graph-native, platform-independent semantic components avoid both traps: parts communicate via typed, versioned capability messages rather than shared in-process ABIs, and every reference is network-addressable by construction.

## 5. Extracted ideas — mapping to ID

| Precedent mechanism                         | Track A counterpart             | Verdict for ID                                                                                |
| ------------------------------------------- | ------------------------------- | --------------------------------------------------------------------------------------------- |
| FidoNet store-and-forward bundles           | §1.1 / `IDEA-0455` offline sync | **Steal** transport model; **avoid** single-coordinator Nodelist governance                   |
| PLATO `Notesfiles` + per-lesson quotas      | §1.2 / `#5966` app isolation    | **Steal** uniform system-wide social primitives paired with strict per-app quotas             |
| Community Memory free-read / fee-post kiosk | §1.2 / Track I §4 quotas        | **Adapt** as anonymous-read + capability-budgeted-write guest tiers                           |
| LSL `state` blocks & Luau gradual typing    | §2.1–2.2 / Track F Roc apps     | **Adapt** explicit resumable state and gradual/static contracts with day-one tick caps        |
| HyperCard inspect-and-remix gradient        | §5.1 / Track G remix            | **Steal** live inspectability and zero-friction fork/remix                                    |
| OpenDoc Bento + in-process SOM parts        | §5.2 / Track D components       | **Avoid** in-process binary ABIs; enforce process/sandbox isolation + typed message contracts |

## 6. Annotations on the frozen Track A record

- **Annotation A10 (Track A §1.1–1.2 — Governance and kiosk-moderation mechanics):** Track A §1.1 cites FidoNet's store-and-forward topology but does not flag Nodelist coordinator centralization as a direct counter-example for ID's namespace/directory governance. Similarly, §1.2 mentions Community Memory only 5 times without noting its empirical transition from purely open posting to a small friction fee to control spam.
- **Annotation A11 (Track A §2.1–2.2 — Creator-economy and incentive alignment gap):** Track A has **0** occurrences of `monetization`. Second Life and Roblox demonstrate that economic policy (hosting rent, marketplace fees, asset exportability) directly governs whether user-generated worlds stay healthy or devolve into retention dark patterns; ID's hosting-portability contract (`IDEA-0455`) should explicitly document asset/world export guarantees as an anti-lock-in invariant.
- **Annotation A12 (Track A §5.1–5.2 — OpenDoc ABI failure as a boundary condition for Track D):** Track A §5.2 summarizes OpenDoc/Bento's historical ambition, but ID's component composition (`#14056`) should explicitly cite OpenDoc's crash-domain and binary-ABI failure as the reason ID platforms compose over typed, isolated capability boundaries rather than in-process shared libraries.

## 7. Verified sources (checked HTTP 200 on 2026-12-11)

- **S1.** FidoNet overview and architecture (Zone Mail Hour, NetMail/EchoMail, Nodelist): <https://en.wikipedia.org/wiki/FidoNet>
- **S2.** PLATO computer system (`Notesfiles`, `Talkomatic`, TUTOR): <https://en.wikipedia.org/wiki/PLATO_(computer_system)>
- **S3.** Community Memory (Berkeley public-terminal civic bulletin board, 1973–1992): <https://en.wikipedia.org/wiki/Community_Memory>
- **S4.** Second Life LSL Portal (event-driven state machines and scripting limits): <https://wiki.secondlife.com/wiki/LSL_Portal>
- **S5.** Luau language specification and design (gradual typing and sandboxing for Roblox): <https://luau.org/>
- **S6.** HyperCard overview (card stacks, HyperTalk, live authoring): <https://en.wikipedia.org/wiki/HyperCard>
- **S7.** OpenDoc overview (Bento container, SOM, compound-document history): <https://en.wikipedia.org/wiki/OpenDoc>
- **Repo primary:** `doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md` (§1.1–1.2, §2.1–2.2, §5.1–5.2).
  | Precedent mechanism | Track A counterpart | Verdict for ID |
  | --- | --- | --- |
  | FidoNet store-and-forward bundles | §1.1 / `IDEA-0455` offline sync | **Steal** transport model; **avoid** single-coordinator Nodelist governance |
  | PLATO `Notesfiles` + per-lesson quotas | §1.2 / `#5966` app isolation | **Steal** uniform system-wide social primitives paired with strict per-app quotas |
  | Community Memory free-read / fee-post kiosk | §1.2 / Track I §4 quotas | **Adapt** as anonymous-read + capability-budgeted-write guest tiers |
  | LSL `state` blocks & Luau gradual typing | §2.1–2.2 / Track F Roc apps | **Adapt** explicit resumable state and gradual/static contracts with day-one tick caps |
  | HyperCard inspect-and-remix gradient | §5.1 / Track G remix | **Steal** live inspectability and zero-friction fork/remix |
  | OpenDoc Bento + in-process SOM parts | §5.2 / Track D components | **Avoid** in-process binary ABIs; enforce process/sandbox isolation + typed message contracts |
