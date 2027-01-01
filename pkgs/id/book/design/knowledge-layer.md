# Design: the knowledge layer

This chapter is design. It describes the knowledge layer as designed in the records of programme #5678 and its neighbours. The archive survey for this book homes 57 records in the combined knowledge-layer and first-apps theme; this chapter carries 31 of them — the records about notes, documents, tags, links, import, export, search and the knowledge programming model, including the worlds-adjacent library and programming-model work filed under the #5955 worlds programme. The other 26 records — the concrete first applications and the program ecosystem ladder — are in [Design: first apps and the ecosystem](first-apps.md). The split is stated in full in [Roadmap, issue map and the design-record index](roadmap-and-issue-map.md), where every one of the 57 records is listed exactly once.

Related chapters: [Design: first apps and the ecosystem](first-apps.md), [The file core: content addressing, names and tags](../concepts/file-core.md).

## The object model: stable notes, signed revisions, typed links

The governing record is `2026-11-01_design_id2048.md` (2026-11-01), the Zettelkasten layer design under epic #2056: multiplayer docs and wiki on ID. The decision it takes: a note is a stable logical object, its content is a sequence of signed immutable revisions, and its links are typed references — not filenames and not generic tags. The record rejects the two simpler options with reasons stated in the record: a `document.put` event cannot be the note, because the event ID changes on every save, so history does not group successive puts into one lineage and links cannot survive edits or renames; and filenames plus generic tags cannot define the note graph, because filenames are mutable locators and tag claims are signed observed-remove claims, not typed directed edges.

The substrate the design builds on is stated in the same record: signed, hash-identified events with a generic `kind` and a causal `after` frontier; document content as blobs; aliases as claims that are never silently selected when contested. Resolution follows the #2047 rule the record adopts: resolve within the viewer's configured stores, show provenance and ties, and persist the stable target ID plus the chosen surface form.

Three boundary statements in the #2048 record constrain everything built on it:

- Live ProseMirror collaboration is transient server state, keyed by filename, held in memory. Save persists a document blob and a signed put; live steps are not durable graph events. The design reuses the live transport and does not treat it as a replicated conflict-resolution model.
- A writer-set view is not a read access-control list. Valid events are stored; a view counts only its configured writer set. Shared use of the knowledge layer waits on a real event and blob access policy, which the record states the current sync wiring does not provide.
- Search at the design baseline covers tag metadata and excludes full-text search. The knowledge layer's search design starts from that baseline, not from a full-text index.

Supporting records: `2026-11-01T16-05-00Z_design_documents_session_frames` (documents as a session frame pair, for web and CLI parity), `2026-11-02T04-52-00Z_feature_note_link_backlink_projection` (note links and the head-based backlink projection — backlinks are a projection of the link graph at a head, not stored data), and `2026-11-09T03-57-04Z_design_id_edit_fork_graph` (the edit/fork graph for notes: forks are first-class graph objects with provenance, not copies).

## The #5678 programme cluster

Programme #5678 is the knowledge-layer programme. Its parentage shows in the records: #5842 (AI over notes) names #5678 as parent, and the cluster records #5843–#5848 and #6435 decompose it.

- `knowledge-layer-extensibility-5843.md` (undated in the archive; issue #5843): the extensibility cluster decision record — how the knowledge layer grows new object types and behaviours without changing the core model.
- `knowledge-layer-attachments-media-5844.md` (issue #5844): the attachments and media cluster — how media attaches to knowledge objects.
- `knowledge-layer-feature-matrix-6435.md` (issue #6435, observation date 2026-11-08): the feature matrix investigation. Its method is part of the design record: every cell carries an evidence type (primary, hands-on, secondary), product facts were observed from vendor documentation on 2026-11-08, unknowns are recorded as unknown with the gap named, and nothing is inferred from a competitor's category. One product in scope, Open Knowledge, is recorded as an explicit identity blocker: identity unconfirmed, most plausible candidate noted as unverified.
- `2026-11-10T20-12-00Z_design_id_content_model` (2026-11-10, cluster record for #5839): the content model decisions the importers and views consume.
- `2026-11-08_design_id5837.md`: the knowledge graph view cluster — local and global views, edges, filters, scale and live behaviour.
- `2026-11-08_design_id5832.md`: multiplayer edit sessions — user experience, lifecycle and participation (issue #5832).
- `2026-11-08T11-06-39Z_design_id_draft_approval_flow`: draft approval queues, outcomes, and rejected-draft forks — a rejected draft becomes a fork, not a deletion.
- `2026-11-08_decision_id5874_thread_resolution.md`: thread resolution and the discussion-to-edit loop — resolved-into links and change proposals connect a discussion thread to the edit it produced.
- `2026-11-08_design_id5830.md`: the note-to-board sharing model — embedded live references, version semantics, reply anchoring, backlinks, and the cross-server case.
- `2026-03-23T12-00-00Z_feature_metadata_tags` (2026-03-23): the metadata tag system, the earliest record in this chapter and the tag substrate the #2048 design builds on.

Sharing and permissions for the layer are designed in `2026-11-08T08-19-40Z_design_id_knowledge_sharing_permissions`, homed with the identity records in the survey and cross-linked here; its read-authority default is the one the AI record below inherits.

## Importers: five products, one object model

Every importer design targets the #2048 object model, so imported content lands as stable notes with revisions and typed links, not as files in a folder:

- `2026-11-08_design_id5845.md` — Obsidian importer (#5845).
- `2026-11-08_design_id5846.md` — Evernote importer (#5846).
- `2026-11-08_design_id5847.md` — Logseq importer (#5847).
- `2026-11-08_design_id5848.md` — Joplin importer (#5848). Continuous sync for Joplin is a separate design, `2026-11-12_design_id9004.md`, homed with the sync records.
- `2026-11-08T08-53-12Z_design_onenote_importer` — OneNote importer.
- `2026-11-10_design_id6436.md` — Notion importer (#6436). A shipped importer crate exists for Notion; its state is in the grounding section below.

The reverse direction is `2026-11-08_design_id6439_knowledge-interchange-and-export.md`: knowledge-layer interchange and full-fidelity export. Export is a design requirement of the layer, not an afterthought: the export must carry the graph — revisions, links, provenance — at full fidelity.

### What the current export evidence covers

- [Atlas Notes revision export](https://github.com/developing-today/code/pull/22580) returns one permitted UTF-8 note revision, with exact source and revision identifiers and publication provenance, through the shared browser and terminal flow. It is not a history export, a portable citation resolver, or a backup of the notebook.
- The [native Interchange route fixture](https://github.com/developing-today/code/blob/ae108f014a57984228aa2de47affca7e6e88cce1/pkgs/id/crates/id-web/tests/default_home_routes_state.rs#L1362) exercises isolated archive behavior: one readable object exports, while a selected object with an unreadable transitive reference yields a generic refusal and leaves the output directory empty. A route fixture does not demonstrate end-to-end account binding or restore a production notebook.
- The next proof for [#22296](https://github.com/developing-today/code/issues/22296) is an independent reader and staged round trip of a synthetic graph. Check two revisions and distinct provenance-bearing links, including two assertions with the same endpoints. Check payload hashes separately from graph identity. For a graph with a denied reference, show that no archive is created rather than silently calling a partial archive lossless. Import must not recreate grants or treat copied provenance as permission to act as the source.

## Query, search and AI over notes

- `2026-11-09_design_id5821.md`: ID queries — result shaping and cursor pagination, a decision record. Query results are shaped server-side and paged by stable cursors.
- `2026-11-08T00-45-00Z_design_id_recommendations` (2026-11-08): recommendations across all object types, v1 design. Recommendations are a knowledge-layer service over the whole graph, not a per-app feature.
- Personalized search ranking for notes is decided in `2026-11-09T01-10-00Z_design_id_search_ranking`, homed with the shell records in the survey and cross-linked here and in [Design: shells and client surfaces](shells-surfaces.md).
- `2026-11-10T21-45-00Z_design_ai_over_notes` (2026-11-10, issue #5842, parent #5678): AI over notes — source-grounded question answering over a user's note corpus, summarisation, citation back to source, and generated audio overviews as a named possibility. The record inherits the parent programme's read-authority ruling verbatim: the default is public read; the owner may grant read to any number of groups and/or users; and the resolution order is object, then user default, then server config, then public — an object's own read setting wins, else the owner's user-level default, else server configuration, else public. The parent's binding corollary, quoted in the record: AI indexing and search must never expose content to a reader the resolution order would deny. The design applies it by treating the model as a reader, not a principal: an AI feature holds no read authority of its own; for each question the system computes the asker's read set, and retrieval, ranking, generation context and citations operate strictly inside that set. Filtering runs before ranking — the record states that rank-then-filter leaks through result counts, phrasing, timing and near-miss snippets — and every factual claim in an answer cites the note it came from.

Two records place agent notes, which is knowledge-layer policy for the programme's own agents: `2026-11-08T13-55-51Z_design_agent_note_placement` (where agent notes live — scratch, memory, repo, Zettelkasten, or ID graph) and `2026-11-10T20-00-00Z_design_agent_note_placement.md` (the placement rule for zettel against repo against ID graph, 2026-11-10).

## The worlds-adjacent programming model (#5955 cluster)

The #5955 worlds programme filed a cluster of records that the survey homes in this theme; they define how libraries and user code behave as knowledge the platform carries:

- `2026-11-05_design_id5965.md` (2026-11-05): compile economics — compiled-world and DLL caching, compile-cost penalties, premium gating.
- `2026-11-05_design_id5997.md` (2026-11-05): effect-language borrowings — which Koka and Unison properties ID tooling emulates, approximates, or skips. The record's three-way disposition (emulate, approximate, skip) is the design output.
- `2026-11-08T17-23-00Z_design_id5963_programming_model`: the programming model — explicit platform contexts for pure libraries.
- `2026-11-08_design_id5969.md`: library typing and upload taxonomy — subtypes, entity attachment, DLL against compile-in, libraries by URL.
- `2026-11-11_roc_library_evidence_5995.md` (2026-11-11): Roc shared-library outputs and host loading, evidence for #5995 — the measured base the library-import design in [Design: shells and client surfaces](shells-surfaces.md) consumes.

## Reader policy before shared notes

[#22254](https://github.com/developing-today/code/issues/22254) tracks the
separate reader policy. A writer-set view determines which authors contribute
to a projection; it must not grant access to the events, their derived index,
or the content named by them. Keep shared collections disabled where a host
cannot enforce both the event and blob read decisions. This is an acceptance
contract, not a claim that the current sync wiring implements it.

- **Use the same scope throughout a read.** Resolve who is asking, the
  collection and object, and which operation is requested before returning
  graph rows. Fetching source content is a separate decision against the same
  reader and current policy, not a right conferred by seeing a content ID.
- **Recheck when work resumes.** Bind a preview or staged fetch to the reader,
  collection and policy revision that produced it. After revocation or a
  changed reader, reauthorize before continuing. A cached authorization result
  cannot extend a grant; a rollback must not make an old decision current.
- **Protect descriptions as well as bytes.** Index results, source labels,
  edge IDs, thumbnails and error fields can describe a protected note. Project
  only what that reader may inspect. When read authority is unknown, return a
  bounded status without the note metadata instead of querying a broader view.
- **Make the offline boundary explicit.** A disconnected host cannot promise
  fresh authorization. Keep separately labeled copies of material already
  shared; revocation can prevent new server delivery, not erase copies a
  recipient already received.

The first acceptance fixture should be a synthetic collection with two
writers, two readers and one shared-looking citation. Vary the writer set
while keeping reader grants fixed, then revoke the grant while leaving the
writer set unchanged. Check live and resumed reads on an independent second
host.

| Case                                                        | Required observation                                                                              |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| Included writer, reader without a grant                     | No protected rows, index details or source bytes are returned.                                    |
| Reader may see the citation but not its source content      | The authorized citation fields are available; the separate content request is refused.            |
| Valid preview followed by revocation before a resumed fetch | The old preview does not authorize delivery. A refreshed decision is independently required.      |
| Different reader opens the same reference                   | The first reader's grant is not reused; the second reader receives only their own allowed result. |

Record event and blob outcomes separately for each host. Do not mark the
sharing gate complete based on a writer projection test or the success of
only one read path.

## What exists today

Grounding, from the surveys for this book (originally checkout `1ccb4a19457`, 2026-11-23; shipped modules re-verified at `3e085b864d67`, 2026-12-30):

- Shipped: the substrate the design builds on — signed document events, blob-backed content, tag claims, aliases, the web collaborative editor with transient live sessions and signed saves, and tag-metadata search. The #2048 record itself documents this baseline from the code.
- Shipped (notes and links, #2048 Phases 1–2): `crates/id-store/src/notes.rs` (#3814) implements stable logical notes over an immutable revision graph (`note.create`, `note.revise`, `note.set_access`, and `fold_notes`), and `crates/id-store/src/note_links.rs` (#3816) implements signed `note.link` references and the derived `project_links` backlink projection.
- Shipped (importers): three importer crates ship under `pkgs/id/crates/` — `id-import-notion` (slices 1–3, #8419/#13522/#13523), `id-import-atproto` (read-only AT Protocol DID/handle resolution, CAR/MST/commit verified repo ingest, provenance manifests, and CLI surface, #13787), and `id-import-local` (metadata-only local text companion intake manifest). The other five note-app importer designs (Obsidian, Evernote, Logseq, Joplin, OneNote) have no shipped crate.
- Shipped in the file core: the did-it tracker module in the facade (`didit`) and the boards module (`boards`) — application modules, not the knowledge layer of this design.
- Shipped (signed recommendation objects and persistent store, #9140): `crates/id-store/src/recommendation_object.rs` (`RecommendationSnapshot`, `RecommendationPage`, `RetentionPolicy`, `HistoryRecord`, `Comparison`; #10173) defines immutable signed recommendation snapshots and pages over `id_core::signed_envelope`; `crates/id-store/src/recommendation_store.rs` (`RecommendationStore`, `RecordBackend`, `MemoryBackend`, `BeforeAfter`; #10189) persists snapshots with before/after rank comparisons; and `crates/id-store/src/recommendation_turso_store.rs` (`TursoRecordBackend`; #18781) provides the durable Turso pipeline backend.
- Still design: the #5678 cluster behaviours, full-fidelity interchange and export (#6439), recommendations as a live graph service (beyond the shipped `id-store` recommendation object and persistence layer above), and AI over notes (#5842, a design record whose status is draft). The tested export slices above do not yet establish full-fidelity knowledge-graph interchange.
- Shipped (reader policy, path-set graph reads, and history/fork controls):
  - `crates/id-core/src/reader_policy.rs` (`ReaderPolicy`, `Operation`, `GrantChange`, `Projection::Unavailable`, `Freshness::Offline`; IDEA-0188, #22254 / #30963) implements the separate per-reader, per-collection, per-operation authorization log and resume recheck required before shared notes.
  - `crates/id-core/src/graph/path_set.rs` (`GraphPath`, `PathSetRequest`, `MAX_PATHS = 256`, `MAX_HOPS = 16`, `MAX_FAN_OUT = 1024`; IDEA-0498, #23395 / #31579), `crates/id-core/src/graph/path_scope.rs` (`ScopedSource`, `HiddenHops`; IDEA-0571, #22904 / #31789), and `crates/id-core/src/graph/read_audit.rs` (`AuditedSource`, `ReadAudit`, `DEFAULT_CAPACITY = 4096`; IDEA-0502, #22904 / #31789) implement batched, deduplicated, capability-scoped path-set graph reads with per-path failure, journal-sequence staleness, and bounded delegated-read audit logs.
  - `crates/id-core/src/history_read.rs` (`HistoryGate`, `HistoryCursor`, `HistoryRefusal`, `RetainedRange`; IDEA-0333 / IDEA-0319, #22966 / #31523) and `crates/id-core/src/fork_quarantine.rs` (`Quarantine`, `Outcome`, `QuarantineError`; IDEA-0301, #22966 / #31523) separate historical content cuts from current authorization positions and add manager-approved fork quarantine with timeout fallback to removal.
  - `crates/id-core/src/schema_lens.rs` (`SchemaPlan`, `MapLens`, `HeadLens`; #23177, #22021, #32202), `crates/id-core/src/schema_lens_graph.rs` (`LensGraph`, `Hop`, `MAX_HOPS = 16`, `GraphError`, `TranslateError`, `BlobError`, `plan_blob`, `plan_from_blob`; #22021, #23177, #32206), and `crates/id-core/src/graph/lens_migration.rs` (`LensMigration`, `RoutedWrite`, `LensRecordError`, `MAX_RECORD_BYTES = 4 * 1024 * 1024`; #32180) add array-element `map` and single-element `head` schema lenses, shortest deterministic forward/backward translation chains with content-addressed plan blobs, and background migration execution with bidirectional write routing.
  - `crates/id-store/src/lens_catalog.rs` (`LensCatalog`, `CatalogEntry`, `CatalogError`, `CATALOG_VERSION = 1`, `MAX_ENTRIES = 4096`, `publish`, `encode`, `decode`, `load_graph`; #22021, #23177, #32223) stores schema lens plan v1 wire bytes in any `BlobBackend`, encodes one canonical CBOR catalog sorted by schema pair, and verifies every blob hash and `plan_hash` when rebuilding a `LensGraph`.

## Living specifications and CI contract

- Capability-scoped graph reads and guest host boundaries follow the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) and the [Roc world Plaza Host ABI v1](../../examples/roc-world/ABI.md) (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, and paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`), alongside the browser [Roc Web Wasm ABI v1](../../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) and the native `x64musl` and `arm64musl` 3-callback stdio platform ([`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc): `roc_init`, `roc_update`, `roc_view`).
- Scheduled checks and automation cadences are tracked in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md), with workspace verification wired in [id-check.yml](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` / `08:41 UTC` plus `workflow_dispatch`, `5`–`60` minute per-job timeouts), Roc game verification in [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` / `07:17 UTC` plus `workflow_dispatch`), and flat patch-series delivery governed by [patch-series-exchange.md](../../../../doc/living/patch-series-exchange.md).
