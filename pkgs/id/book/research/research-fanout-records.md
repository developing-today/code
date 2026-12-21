# The research fan-out records: what the nine dated track records add

_Part of the ID research fan-out ([#18437](https://github.com/developing-today/code/issues/18437)), written 2026-12-04 on branch `feat/id-integrity-and-fanout` (base `492cdecb3`). It indexes the nine dated Phase 1 track records under `doc/2026-12-02T19-30-00Z_research_track-*/README.md` against the book's track chapters. It adds no new findings: each row points at sections of a record that its book chapter summarises briefly or leaves out._

## The answer first

Each research track (A–I) exists twice. The book chapter is the short, maintained synthesis. The dated record is the long, immutable working document: about 1.2 MB across nine files, with matrices, verified-upstream checks and candidate issues. Read the chapter first. Open the record when you need the full comparison table, the exact proposed format, or the evidence behind a claim. The records are frozen as of 2026-12-02. Where code landed afterwards (for example platform declaration #18876 and pre-flight #18877), the book chapter and the code win.

## Track by track

| Track | Book chapter | Dated record | What the record adds beyond the chapter |
| --- | --- | --- | --- |
| A — history and prior art | [Shared worlds before ID: history and prior art](research-history.md) | [track A record](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md) | Per-system sections: BBS door games and FidoNet, PLATO and Community Memory, LambdaMOO/MUSH, Habitat, Meridian 59/Ultima Online/EverQuest, then Second Life, Roblox, Minecraft, Garry's Mod, VRChat and There.com, each with mechanisms to take and to avoid. |
| B — data, stores, blobs, journals | [Data: store pluralism, graph access patterns, and namespaces](research-data.md) | [track B record](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md) | The store-pluralism comparison matrix behind separate store ports (IDEA-0014), the GraphBLAS semiring mapping (IDEA-0442), the Rust Falcor adopt/adapt/clean-room verdict (IDEA-0445 vs IDEA-0015), and the blob (IDEA-0450) and journal (IDEA-0449) object designs. |
| C — graph access, query, OCAP | [Graph access, live query, and OCAP: who may ask the graph what](research-graph-access.md) | [track C record](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md) | Live-query delta subscriptions, external object creation outside an app, one typed query IR with three surfaces, formal zero-leak invariants for capability-filtered evaluation, and the p2panda + Willow + Spritely interop layering with per-transport capability encoding. |
| D — platforms, components, capabilities, ECS | [Platforms: declarations, translatability, and pre-flight](research-platforms.md) and [Platforms: components, specializations, and capability composition](research-platform-composition.md) | [track D record](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md) | The 39-kind translatability catalogue plus 12 proposed `semantic/2` kinds, the four divergence severity tags, the full specialization declaration format (§2.3, used verbatim by the tutorial in [App development: start with a portable guest](../development/app-development.md)), and the EBNF grammar for capability-requirement expressions (IDEA-0446). |
| E — protocols and transports | [What an outside agent can reach: REST, WebSocket, GraphQL and the long tail of transports](research-transports.md) | [track E record](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md) | The dependency ground truth from `Cargo.toml`/`Cargo.lock`, the client × server matrix for REST, WebSocket and GraphQL with code-cited gaps, the 19-carrier long-tail matrix, the transport-independent envelope argument, and per-class latency and bandwidth budgets (IDEA-0454). |
| F — apps and starter library | [Apps: kinds not yet built, a starter library, and fantasy consoles](research-apps.md) | [track F record](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md) | The audit of all 42 landed apps, the calculator and calendar conformance families, the 32-game matrix (12 landed, 20 gaps), hidden-information and fair-randomness designs, and the fantasy-console capability matrix (IDEA-0452, IDEA-0453). |
| G — purity and reproducibility | [Purity levels: what an app may depend on, and what a re-run needs](research-purity.md) | [track G record](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md) | The ordered six-level sketch with a fail-closed top element, per-level admission rules, a unified `app.toml`/`world.toml` schema proposal, and the `ID-PCAP-v1` phase-capture format with BLAKE3 commitments and redaction rules (IDEA-0451). The book chapter refines the chain into an input-class set, as landed in `app_level.rs`. |
| H — scale, hosting, reflection | [Scale, hosting shapes, and the long horizon](research-scale-hosting.md) | [track H record](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md) | Five quantified scaling cliffs (query fan-out, journal tip contention, blob egress, hot-name storms, runtime memory and file-descriptor ceilings), the four hosting shapes with graduation and evacuation protocols (IDEA-0455, IDEA-0021), and the first standing 3-month/1-year/2-year/5-year reflection memo written for two routine users. |
| I — cross-cutting gaps | [Gap areas: versioning, governance, abuse, accessibility, discovery, backup, deprecation](research-gaps.md) | [track I record](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md) | A unified conformance kit and app test harness, time-travel debugging from journals (IDEA-0456), deterministic multiplayer simulation testing, a four-mechanism live schema migration design with multi-version peer coexistence, and naming governance. |

## How the records feed the inventory

Every idea a record proposes is a row of the [machine-readable inventory](idea-inventory.toml), summarised in [The ID idea inventory: every recorded idea, its dependencies, and the priority order](research-idea-inventory.md). The records keep their original candidate-issue lists. The inventory is the live, deduplicated view, so use its `IDEA-####` ids, not record-local numbering.

## Supplements (2026-12-09 pass, #21513)

The supplement pass deepens individual track topics with deployed-history evidence, as new dated records — the frozen 2026-12-02 records are never edited; the supplements annotate them.

| Supplement | Annotates | What it adds |
| --- | --- | --- |
| [Append-only log precedents for graph-native journals](https://github.com/developing-today/code/blob/main/doc/2026-12-09T17-31-00Z_research_supplement-journal-append-only-precedents/README.md) | Track B record §5 (`id.journal/v1`, IDEA-0449) | Secure Scuttlebutt feeds, Hypercore, and the Certificate Transparency ecosystem (Trillian, Sigsum, Rekor) mapped onto §5's four-layer defence; annotations A1–A4, incl. the retention/shortening position §5 lacks. |
| [From Earthstar to Willow](https://github.com/developing-today/code/blob/main/doc/2026-12-09T17-31-00Z_research_supplement-earthstar-to-willow/README.md) | Track C record §3 (Willow/Meadowcap interop) | Earthstar's deployed history and how its shortcomings produced Willow's design (Meadowcap, 3D areas, range-based set reconciliation); annotations C1–C2, incl. the lineage's deletion/ephemerality lesson. |

## December 10 supplements

The [pickup review](https://github.com/developing-today/code/blob/main/doc/2026-12-11_id-pickup-review/README.md) follows Tracks A, C, D, F, H and I into shipped code and executable work. It covers independent game-engine presenters, input and small devices, a useful Atlas-backed app, and hosted placement measurements. The accompanying patch ledger checks producer research against existing filings and merged work.

## Reflection: what a routine reader will want next

- **After 3 months:** each book chapter links its own record section by section, so this index is needed less.
- **After 1 year:** records whose proposals have landed get a dated "superseded by" note in the book chapter. The records themselves stay immutable.
- **After 2 years:** a second fan-out writes new dated records rather than editing these, and this index gains a column per pass.
- **After 5 years:** the history in these records explains why the shipped design looks the way it does, which matters most once nobody who wrote them is around.
