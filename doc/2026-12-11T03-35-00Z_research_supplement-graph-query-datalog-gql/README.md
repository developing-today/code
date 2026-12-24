# Graph Query Languages & Capability-Filtered Evaluation Precedents

- **Date**: `2026-12-11`
- **Annotates**: `doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md` — §1–2 (Graph Access Improvements, Canonical Typed `GraphQueryIR`, and Zero-Leak Capability-Filtered Query Evaluation, `#10236`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Provenance**: All external primary source URLs live-verified HTTP 200 on `2026-12-11`. Frozen Phase 1 track documents are never edited; this supplement adds sourced query-language semantics and concrete ID design annotations (`C6`–`C8`).

## 1. Three Query Surface Families Over One Canonical Typed IR

Track C §2.1 recommends compiling multiple user-facing query surfaces onto a single typed `GraphQueryIR` rather than maintaining separate execution engines:

- **Datalog ([Soufflé](https://souffle-lang.github.io/) & [Datomic Query](https://docs.datomic.com/query/query-data-reference.html))**: Declarative Horn-clause / EAVT-triple logic programming with stratified negation and recursive fixpoint evaluation (ideal for transitive capability reachability, lineage chains, and incremental delta maintenance). Datomic's immutable-database-as-a-value (`as-of` / `since`) maps directly onto ID's signed triple history and snapshot-pinned reads.
- **RDF / Semantic Web ([W3C SPARQL 1.1 Query](https://www.w3.org/TR/sparql11-query/))**: Standardizes basic graph patterns (BGPs), `OPTIONAL`, `FILTER`, property paths (`+`, `*`), and named graphs (`GRAPH ?g`) over `(Subject, Predicate, Object)` triples—matching `id-store/src/graph_index.rs`'s `SPO`/`POS`/`OSP` index layout directly.
- **Property Graphs ([openCypher](https://opencypher.org/) & [ISO GQL](https://www.gqlstandards.org/))**: Pattern-matching ASCII-art syntax (`(a)-[:REL*1..4]->(b)`) standardized as ISO/IEC 39075 (GQL). Excellent for human authoring and bounded-hop traversals (`#21524`), provided unbounded variable-length path patterns (`*`) are rejected or capped at admission time.

## 2. Zero-Leak Capability Filtering & Bounded Evaluation Traps

Across all three families, two classic bugs break security or availability on multi-tenant graphs:

1. **Post-filter existence leaks**: Evaluating an aggregation (`COUNT`, `EXISTS`, `NOT EXISTS`, or `OPTIONAL`) over the unfiltered store and redacting rows only at serialization leaks the existence of unauthorized triples via counts, negation outcomes, or timing. Capability predicates MUST be pushed down into the base triple-scan operator inside `GraphQueryIR` _before_ joins, negations, or aggregations execute.
2. **Unbounded recursion & Cartesian blowups**: Unbounded SPARQL property paths (`*`), unrestricted Datalog recursion, or unindexed Cypher/GQL joins can exhaust memory/CPU on a single query unless `GraphQueryIR` enforces mandatory hop bounds (`#21524`), keyset cursor pagination (`#21519`), and fuel/row-scan budgets.

## 3. Concrete ID Design Annotations (`C6`–`C8`)

- **C6 — Push capability visibility down to the `GraphQueryIR` base-scan node**: Every triple scan in `GraphQueryIR` must take the caller's resolved `CapabilityCohort` predicate before any join, `OPTIONAL`, `NOT EXISTS`, or `COUNT` runs, guaranteeing identical results to executing the query over a physically isolated subgraph containing only authorized triples.
- **C7 — Reject unbounded path/recursion queries at IR validation**: Require explicit `max_hops`, `max_rows_scanned`, and keyset cursor limits (`#21519`, `#21524`) on every surface compiled to `GraphQueryIR`, returning a structured budget error rather than an OOM or timeout.
- **C8 — Pin every paginated or multi-step query to an explicit graph snapshot watermark**: Following Datomic's immutable-value discipline, bind keyset cursors to a snapshot/log watermark so concurrent writes never skip or duplicate triples across pages.

## 4. Verified Primary Sources

- Soufflé Datalog Engine: <https://souffle-lang.github.io/>
- Datomic Query Data Reference: <https://docs.datomic.com/query/query-data-reference.html>
- W3C SPARQL 1.1 Query Language: <https://www.w3.org/TR/sparql11-query/>
- openCypher Project: <https://opencypher.org/>
- ISO GQL Standards: <https://www.gqlstandards.org/>
