# ID Project — Research, Aggregation, Book, and Build Fan-Out Prompt

_Authored 2026-12-02 (Archer, from Drew's brief of 2026-12-02 12:40 CST). This is a work order for an agent or a fleet of agents. It is written to be handed off whole: the coordinator runs Phase 0 first, fans out Phase 1, aggregates in Phase 2, writes the book in Phase 3, and starts building in Phase 4 — then keeps looping._

---

## 0. What this is and how to run it

The ID project is a platform for worlds and apps: a graph at the center, apps written in Roc, many platform front-ends (web/HTML, HTTP, terminal, Gemini, and more), capability-based security, and local-first peer-to-peer reach (iroh). A first multiplatform suite has landed; the ID book has a start on collecting the project's ideas. This prompt commissions the deep pass:

1. **Mine everything that already exists** — every idea already recorded anywhere in the repo — before inventing anything new.
2. **Fan out research** into history, prior art, storage, graph technology, platforms, protocols, and app kinds.
3. **Aggregate** all of it into one structured, priority-ordered, dependency-aware backlog, filing the GitHub issues that don't exist yet.
4. **Write it into the ID book** as real chapters — platform development and app development first-class among them — with worked demo tutorials.
5. **Begin executing** the highest-priority items, and keep reflecting as each concept lands on what a long-term user would want next.

Working rules for whoever runs this:

- Work in the code repo (`developing-today/code`) under its AGENTS.md: worktrees, one writer per file, PRs with merge commits, `Closes #N` only for individually verified work.
- Research findings land as dated records in the repo's `doc/` area and as living chapters in the ID book. A summary in chat is never the only record.
- Every claim in a research document carries its source (paper, repo, docs page, issue, or firsthand experiment). Mark speculation as speculation.
- Assume everything built will be **heavily used**: design for hundreds to thousands of concurrent users, terabytes of data and bandwidth, scaling up and out — **while still local-first and peer-to-peer**. A user must be able to host a simple server on their own machine and invite a friend by ticket (an iroh node ID / ticket) with no central infrastructure in the path.
- When a concept completes, stop and reflect before moving on: _what would someone who uses this routinely want or expect after 3 months, 1 year, 2 years, 5 years?_ Record the reflection in the book chapter or the issue; let it generate follow-up items.

---

## Phase 0 — Mine the corpus first (do this before any new research)

Go through **every resource in the code repo**:

- All markdown: `doc/` (living docs and dated records), the ID book sources, READMEs, design docs, specs.
- All code: the ID crates, the Rust platform/runtime code, and the Roc code (apps, libraries, platform hosts).
- **All open issues** (and a skim of closed ones for rejected/deferred ideas and the reasons).

Pull out **every idea, concept, proposal, TODO, half-design, and open question** — including the ones buried in issue comments and doc asides. For each, record: the idea in one sentence, where it came from (file/issue/link), what it depends on, what it would unblock, and a rough size.

Produce:

1. **A structured idea inventory** in a machine-adjustable format (a single structured file — TOML, JSON, or structured markdown with stable fields; your choice, but it must be diff-friendly and editable by later passes). Every entry gets a **stable placeholder ID** (e.g. `IDEA-0001`) that never changes once assigned.
2. **A dependency graph** over the inventory: which ideas block, enable, or merely relate to which others (tokens, persistence, storage, graph layer, capabilities, transports, rendering, tooling — everything).
3. **A priority-ordered list** derived from the graph: foundational items first (things many others depend on), then high-leverage, then breadth. State the ordering rule you used; don't just assert an order.
4. **A gap pass**: ideas the corpus clearly implies but never states (a feature whose counterpart exists, a platform promised but unspecified, a TODO with no owner). Add them to the inventory, marked as inferred.

The ID book already has a start on this collection. **Expand that start in place** — do not start a parallel list that will drift from it.

**Placeholder-ID protocol for issues:** where an inventory item needs a GitHub issue that doesn't exist yet, file it. Where a PR or doc must reference an issue that hasn't been filed at writing time, reference the placeholder ID; when the issue is filed, the PR body (or a follow-up commit) replaces the placeholder with the real issue number. Never let a `Closes` keyword point at an issue whose individual completion has not been verified.

---

## Phase 1 — Research fan-out

Run these tracks in parallel. Each track produces a research document (in depth, sourced) plus new inventory entries and candidate issues for Phase 2.

### Track A — History and prior art: social worlds, games, and shared computing

Dig into new _and old_ research and practice. The ID project is a shared-world system; people have built these before, and their lessons are cheap to inherit and expensive to rediscover.

- **Early community internet**: BBS culture and software (door games, message bases, FidoNet), timesharing systems and their social norms (Community Memory, PLATO — notes, talkomatic, early multiplayer games), MUDs/MOOs (LambdaMOO's object model, permissions, and governance; MUSH/MUCK variants), early graphical worlds (Lucasfilm's Habitat — the founding lessons paper trail — Club Caribe), and the first MMOs (Meridian 59, Ultima Online, EverQuest) at the level of architecture: zoning, instancing, interest management, persistence of player creations.
- **Previous social games and platforms**: Second Life (user-created content economy, scripting model — LSL — and its capability mistakes), Roblox, Minecraft (modding, redstone as computation, server ecosystems), Garry's Mod, VRChat, There.com, Active Worlds, Furcadia. What made each one's app/world model succeed or fail? What did users build that the designers never anticipated?
- **Xerox PARC**: Smalltalk's everything-is-an-object and live environments, the Alto/Ethernet personal-computing model, Interlisp, NoteCards and hypermedia, Mesa/Cedar. Which of their ideas about live, inspectable, user-programmable systems belong in ID?
- **Sun Microsystems**: NFS's stateless protocol design, "the network is the computer," Java's write-once-run-anywhere promise and where it broke, NeWS, Jini's discovery and leasing. Leasing in particular: capabilities and registrations that expire unless renewed — evaluate for ID's capability and namespace systems.
- **Other lineages worth a pass**: HyperCard (stacks, user scripting, the authoring gradient from user to programmer), OpenDoc/Cyberdog (compound documents, component embedding), Croquet / Open Cobalt (replicated computation, late-bound P2P worlds), Plan 9 (everything is a file, per-process namespaces — directly relevant to capability composition and storage abstraction), the capability-security lineage itself (KeyKOS, E, Joule), Inform/Twine (authoring worlds as text), fantasy consoles (see Track F).

For each source system: what it did, the mechanism (not just the vibe), what ID should steal, what ID should avoid, and the citation.

### Track B — Data: stores, graphs, blobs, journals

The graph is the center; storage must be plural, operator-chosen, and scalable.

- **Store pluralism**: design for a variety of store backends behind one abstraction. Investigate at minimum: local SQLite-class embedded stores; a large central store connecting many smaller SQLite-level stores (hub-and-spoke sync); log/stream stores — **Redpanda** and **NATS** (including JetStream) as graph-change feeds and replication spines; **Parquet** files and **S3-compatible object buckets** as stores — both as many small files and as whole SQLite files parked in a bucket; plain flat files where they honestly win. For each: consistency model, latency, offline behavior, cost at terabyte scale, and which ID workloads it fits (hot graph, cold history, media blobs, journals, backups).
- **Graph databases and graph tech**: survey existing graph databases and libraries (native graph stores, RDF/triple stores, property graphs, Datalog engines, CRDT-graph hybrids) and **graph BLAS** (GraphBLAS / SuiteSparse) for analytics over very large graphs. What belongs in-process, what behind the store abstraction, what as an optional accelerator?
- **The Rust Falcor**: investigate the Rust implementation of Falcor-style graph data fetching (path-based queries over a graph model, caching, batching) as a possible access pattern for clients and apps fetching exactly the subgraph they need.
- **Blobs**: a generic blob concept — a graph object whose metadata carries the content hash of an external blob (PNG, MP4, tile sets, audio). The graph links blob-objects (this one is the successor of that one; this one derives from that one) without ingesting every byte. Investigate content addressing, dedup, garbage collection of unreferenced blobs, and blob replication across peers.
- **Journals on the graph**: today some apps keep JSON/JSONL logs for persistence and reproducibility. Design the graph-native replacement: a journal as a **linked list of graph objects** — per world run, per user, per session, or a combination. The contract: a journal has a **starting ID** passed in, and optionally a **latest ID** so a reader doesn't re-validate the whole chain every time. Solve the forgery problem: anyone can write an object claiming any predecessor — how does a reader know which link is the _real_ next entry? (Signatures, single-writer capabilities, hash-chaining — evaluate.) Flat files may still win for specific performance cases; name them honestly.
- **Storage abstraction for apps**: apps should almost never name file locations. Operators choose where and how data is stored; apps express _needs_ ("a durable append-only journal," "a blob of at most N bytes," "a scratch area for this session") and the platform satisfies them from the operator's configuration. Only exceptional worlds may demand a specific location — and that demand must be a declared capability (see Track D), visible to clients before they connect.
- **Namespaces**: human names over IDs. "Enter the chess world" should land at whatever the user's default upstream considers the best chess world/app. Design: namespace resolution, upstream opinions/defaults, name disputes and squatting, petname-style local overrides, and how namespace entries themselves live in the graph.

### Track C — The graph layer: access, query, and object capabilities

- **Graph access improvements**: how apps and clients read the graph today, and what hurts. Live queries (subscribe to a query result and receive deltas), creating **new objects, entities, and links from outside an app** (tooling, other apps, agents), schema/type evolution for graph objects, indexing, and pagination at scale.
- **Query languages and integration**: evaluate the query surface — what exists, what a Datalog-style or path-style (Falcor-like, Track B) surface would add, and how queries compose with capabilities (a query must never become a capability leak: results filtered by what the querier may see).
- **OCAP support, deepened**: object capabilities are ID's security spine. Investigate how best to combine graph query with **peer-to-peer OCAP technology**: specifically **p2panda** (local-first data sharing, operations and documents) with **Willow** on top (capability-based, three-dimensional willow-style sync / Earthstar-lineage storage), and the Spritely line (Goblins, CapTP, petnames) where it fits. Deliverable: a concrete interop design — which layer does what, where capabilities are minted/attenuated/revoked, and how a capability travels over each transport.
- **Interoperability capabilities** generally: what it takes for non-ID systems (a REST-only agent, a fediverse server, a plain web page) to read, write, and play — see also Track E.

### Track D — Platforms: components, specializations, and capability composition

This is the heart of the platform side of the book.

- **Component translatability**: catalogue the component types that translate across platforms (text, buttons, grids, images, forms…) and research **new component kinds** that could translate to several platforms even if not all. For each component: its semantics, its per-platform renderings, its degradation when a platform can't do it justice.
- **Platform specializations, honestly declared**: an app may primarily support the portable component set and _additionally_ specialize — HTML-specific components, raw HTTP behaviors, CSS, terminal-specific features, Gemini-specific idioms — things that are **not universally translatable**. Rule: specializations must be **clearly visible and queryable by clients before connecting**, so a user always knows whether everyone in a world is running the same code or whether connecting over HTTP behaves differently from connecting over terminal or Gemini. Design the declaration format, the query mechanism, and the client UX for "this world acts differently on your platform."
- **Capability requirements as expressions**: worlds and apps declare what they need from the platform in a composable constraint language: **required** vs **optional** capabilities, **all-of**, **any-of**, preference-ordered alternatives ("one of these, in this order"), and graceful degradation ("works without file access; uses it if present"). A world might _require_ HTTP access but merely _use_ file access if available — and skip it correctly when it isn't.
- **Capability composition into custom platforms**: platforms are composed from capabilities. Examples to design concretely: a terminal platform that additionally supports direct HTTP calls from Roc apps (same as a regular terminal, except apps may `curl` a specific address set); a platform with file access isolated **per user**, **per world**, or **per world-user pair**; a world that uses _both_ file and HTTP access, composing the two. On the server side, the platform must be able to **automatically generate the exact capability combination** a world declares, and hand the app exactly that — no more.
- **Client pre-flight**: a client must be able to know **whether it can run a world before trying** — missing privileges or capabilities on its side must be discoverable up front, with the specific gap named. Design the negotiation: world declares requirements → client/platform evaluates → exact shortfall reported, or the session starts with a known, agreed capability set both sides can inspect.
- **New platforms to build**: from the component research, propose new platform front-ends (and what each unlocks). Include the **high-performance terminal path**: a terminal client speaking the **Kitty graphics protocol** can render very fast (120 fps class), but the heavy work — talking to an arbitrary DLL or executable, or a game engine like **Bevy** — should live in a **companion platform process** in a server role, either on the user's machine or remote, in direct communication with the terminal. The terminal then offers access to the world through a standard platform surface _without_ needing arbitrary local access itself — and this split may also be the scale story (the companion does simulation; the terminal just renders). Design this two-process platform properly: protocol between them, trust boundary, what happens when the companion is remote.
- **Performance architecture**: **ECS** (entity-component-system) as the execution model for very large simulations; hundreds to thousands of concurrent users in one world; interest management, replication rates, and what the graph layer must do to not become the bottleneck. Benchmarks or it didn't happen: every performance claim in a research doc needs a measurement plan.
- **Platform development method**: best practices and common conventions for building a platform at each capability level; a **conformance test kit** so a new platform can prove it honors the contracts (capability honesty, component semantics, journal contract); improving the **client-side ability to reason** about what capabilities each world and platform requires (introspection APIs, dry-run negotiation, explainable refusals).

### Track E — Protocols and transports: REST, WebSocket, GraphQL, and the long tail

- **Audit what exists**: how good is ID's support today for **REST**, arbitrary **WebSocket** protocols, and **GraphQL** — as both client and server? An agent or tool that speaks only one of these should be able to build real things here. File the gaps as issues with evidence.
- **Asymmetric and mixed paths**: sending over one medium and receiving over another is a first-class pattern in this project (see the multi-transport work: relays, Tor, Noise netlayers, Veilid, ActivityPub, ATProto, email, MQTT, HTTP/REST, MCP, IRC, chat bots, Gopher/Gemini, telnet beside SSH, physical media). Research what each transport implies for the capability and journal contracts — a capability or a world must mean the same thing regardless of the wire.
- **Latency honesty**: a REST-only agent can play a turn-based game with a human easily; a real-time game over REST means polling latency and extra work on the agent's side unless it upgrades to server-sent events / WebSocket / a relay. Quantify the budgets per transport class and write them into the platform guidance so app authors choose knowingly.

### Track F — Apps: kinds not yet built, and a starter library

App development is based around Roc and the worlds/utilities/games/tools built on it.

- **New app kinds**: investigate kinds of apps that don't exist yet in ID and what platform capabilities each would need — especially apps that **manipulate data outside themselves**: live-querying graph elements, creating objects/entities/links in the shared graph, curating namespaces, moderating, bridging to external systems, acting as gatherers for other apps (see Track G's phase pipelines).
- **A starter library of small, excellent apps**: calculators (a family, not one), calendars, and **a few dozen classic games** — arcade, card, dice, and board games. These are the conformance suite in disguise: if the platform can't host a good chess, a good poker, a good Asteroids, and a good solitaire with the same component set, the platform is missing something. Each game is also a demo of specific capabilities (turn-taking, hidden information, real-time input, shared state, spectators).
- **Emulators and fantasy consoles**: Pico-8 support exists as a reference point — what other emulator/fantasy-console targets could be platforms or app hosts (TIC-80, WASM-4, Pyxel, full retro emulators)? A fantasy console is a platform with a tiny, fixed capability set — a perfect test of the capability-declaration machinery.
- **Utilities, tools, and website equivalents**: the everyday tools a user expects (notes, lists, chat, file drop, whiteboard, polls, wikis…) and what "website equivalents" means for ID: can a normal website be an app here, and can an app here present as a normal website?
- **User assets in apps — tilesets and sprites**: copy the ID-based layout that lets an app stay relatively pure: an app declares "a user sprite lives here" and provides default sprite/tile sets to choose from; users may supply their own **within constraints the app expresses**; the app chooses whether other users see a given user's custom sprite. Generalize: user-provided assets as graph-referenced blobs (Track B), with visibility and substitution rules declared by the app, enforced by the platform.
- **Improving Roc's expressiveness for this**: what can't be said in Roc today that app authors need (effects for capabilities, journal/graph primitives, component descriptions, concurrency for simulations)? Concrete language/platform proposals with motivating app examples — file them as issues against the Roc platform work, not just prose.

### Track G — Purity, reproducibility, and the capability levels of apps

Define the taxonomy precisely; apps declare their level; clients and operators rely on it.

Levels to define, name, and give contracts for (refine this list — it is a starting sketch):

1. **Pure**: input in, output out. A pure Roc library. No graph, no IO.
2. **Reproducible-with-dependencies** (Nix-build-like): may read declared dependencies and write outputs, but re-running yields the same result — from cache or by regeneration. The output is a function of the declared inputs, full stop.
3. **Journal-pure**: impure only in that it appends to / reads from its journal(s) — the journal (Track B) is part of the declared input (starting ID in, entries out), so a run is reproducible given the journal state.
4. **Graph-contained**: all inputs and outputs are graph objects it has capabilities for. Impure, but the impurity is fully visible in the graph.
5. **Fetch-impure**: reproducible except for named external fetches (e.g. a GET to a weather service). The fetch set is declared; everything else is contained.
6. **Gatherer / phase pipelines**: an impure shell app gathers inputs from other apps and services, then loads a _pure_ app with those inputs, and repeats the gather→compute cycle in phases. The core stays reproducible as long as each phase's inputs and outputs are captured — design the capture format so a whole multi-phase run can be replayed.

Cross-cutting: how apps **embed, reuse, remix, and transpose** each other across platforms and environments; how a world's declared purity level composes when it embeds apps of different levels (the world's level is presumably the maximum — prove or refine); caching and memoization keyed on content IDs.

### Track H — Scale, hosting, and the long horizon

- **Scale targets**: hundreds of users routinely, thousands at peak, terabytes of graph + blob data, serious bandwidth. Where are the cliffs (graph query fan-out, journal validation, blob replication, namespace resolution)? Load-test plans for each.
- **Hosting shapes**: a simple server on a local machine; a friend connecting by iroh ticket; a community hub; a big central deployment. The same world should move between shapes without rewriting — what does the platform owe each shape?
- **The reflection loop**: at every completed concept, the 3-month / 1-year / 2-year / 5-year questions from §0. Additionally, once per aggregation pass, write a short "what a routine user would expect next" memo and fold its conclusions into the priority order.

### Track I — Additional areas (check these too; the brief surely missed some)

- **Conformance and testing**: platform conformance kits (Track D), app test harnesses, deterministic replay from journals as a debugging tool (time-travel debugging), simulation testing for multiplayer worlds.
- **Versioning and migration**: world/app version upgrades against live graph data; schema migration; what happens to a saved world when its app changes.
- **Identity and naming governance**: namespace squatting and disputes, upstream trust (whose "best chess" opinion do you take?), key loss and recovery for identities and capabilities.
- **Abuse and economics**: spam, griefing, and resource abuse in open worlds; quotas as capabilities; moderation tooling as apps.
- **Accessibility and i18n**: components must degrade accessibly per platform; text direction, localization of apps and worlds.
- **Audio and media**: sound/music components and their translatability; streaming media as blobs.
- **Discovery**: finding worlds/apps/people across namespaces and upstreams; search over the graph.
- **Backup and restore**: whole-world export/import as graph + blobs; disaster recovery for a hub store.
- **Observability for authors**: what a world author can see about their running world (who's connected, with what capabilities, at what cost).
- **Deprecation policy**: how components, capabilities, and platforms are retired without stranding worlds.

---

## Phase 2 — Aggregation

1. Merge Phase 0's inventory and Phase 1's findings into **one structured backlog**: every item with its placeholder ID, summary, source, dependencies, priority, and status.
2. Build/refresh the **dependency graph** and derive the **priority order** (foundations → leverage → breadth), with the ordering rule stated.
3. **File the missing GitHub issues**: one issue per actionable item that lacks one, with the inventory ID in the body; replace placeholder IDs with real issue numbers in the inventory and in any PR bodies that referenced them. Dedupe ruthlessly against existing open issues — an existing issue gets a comment linking the research, not a twin.
4. Publish the aggregation as a dated record in `doc/` and link it from the book.

## Phase 3 — Write the book

Expand the ID book with comprehensive sections, at minimum:

- **Platform Development**: the capability model, component contracts and translatability, specialization declarations, capability composition, conformance testing, performance architecture (ECS, the terminal+companion split), and platform best practices per capability level.
  - **Demo tutorial**: build a tiny example platform from nothing, then expand it step by step until it supports all the basic functionality the established platforms share (the web platform as the reference set).
- **App Development**: Roc apps and worlds end-to-end — purity levels and their contracts, journals, graph access and live query, namespaces, user assets, multiplayer patterns per transport class.
  - **Demo tutorial**: build a small app that works unchanged on the web, terminal, HTTP, and Gemini platforms; then expand it with **one specialized function** from a specific platform — e.g. writing files to a dedicated folder belonging to that one app — declaring the specialization and the capability requirement exactly as the book prescribes, and showing what other-platform clients see when they connect.
- **Research chapters/sections** for each Phase 1 track's findings (history lessons, storage design, graph query + OCAP design incl. p2panda/Willow, protocol audits), cross-linked to the issues that will implement them.

Book changes land as a commit or a series of commits via PR, following the book's existing structure and the repo's book-update discipline: any statement a code change later falsifies gets updated in the same PR as the code.

## Phase 4 — Execute, and keep going

1. Begin with the **highest-priority items** from the Phase 2 order. Work them as normal fleet work: issues → branches/worktrees → PRs → verified merges.
2. After each item or concept lands, run the **reflection** (§0 / Track H): what does a routine user want next, at 3 months / 1 year / 2 years / 5 years? File what surfaces; re-run the priority derivation when the graph changes materially.
3. Keep the inventory, the dependency graph, and the book **live**: every landed item updates all three in the same pass. The backlog is a maintained instrument, not a one-time report.
4. Report progress per completed phase and per landed concept — substance, links, and what changed in the priority order — not per-action narration.

---

## Deliverables checklist

- [ ] Phase 0 inventory (structured file, stable placeholder IDs) + dependency graph + stated priority rule, merged into the ID book's existing collection.
- [ ] Phase 1 research documents, one per track (A–I), each sourced, each ending with "ideas for the inventory" and "candidate issues."
- [ ] Phase 2 aggregated backlog + filed issues + placeholder IDs resolved to real numbers.
- [ ] Phase 3 book chapters: Platform Development (with the tiny-platform demo), App Development (with the cross-platform app demo + specialization expansion), and the research sections.
- [ ] Phase 4: first highest-priority items in flight or landed, with the first reflection memo written.
