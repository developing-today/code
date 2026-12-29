# `llm-wiki` — LLM-Maintained Markdown Knowledge Bases & Graph Indexing

- **Status:** `Researched (Deep — Upgraded from Starter)`
- **Category:** `software-tool`
- **Lane:** `lane4-databases-authz-infra`
- **Tracking Issue(s):** `#20785`, `#28273`, `#9097`
- **Related Entries:** [`agent-fs.md`](agent-fs.md), [`prosemirror.md`](prosemirror.md), [`id-graph-v1.md`](../protocols-standards/id-graph-v1.md), [`embedded-graph-databases-2026-ladybugdb-helixdb-post-kuzu.md`](embedded-graph-databases-2026-ladybugdb-helixdb-post-kuzu.md), [`turso-libsql.md`](turso-libsql.md)
- **Last Researched:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

`llm-wiki` denotes an architectural pattern—popularized by Andrej Karpathy's Git-backed Obsidian/Markdown LLM wiki recipe—in which an LLM continuously ingests raw sources, compiles and cross-links structured Markdown entity/concept pages, and maintains human-readable catalogs (`index.md`, `log.md`) inside a Git repository ([Karpathy LLM Wiki Gist](https://gist.github.com/karpathy/442a6bf555914893e9891c11519de94f)). Rather than relying solely on opaque vector-embedding RAG, the agent navigates explicit document structure, links, and—at scale—a deterministic property-graph index.

## 2. Architecture, Mechanics & Scaling Curve

- **Three-Layer Git/Markdown Topology (Verified):**
  1. **Raw collection (`raw/`):** Immutable clipped sources (articles, papers, local downloaded assets/images) treated as primary evidence.
  2. **Compiled wiki (`wiki/`):** LLM-owned Markdown entity, concept, comparison, and synthesis pages with YAML frontmatter (tags, dates, source counts) and bidirectional links.
  3. **Navigation & audit files (`index.md`, `log.md`):** `index.md` provides a categorized one-line-per-page catalog the LLM reads first before drilling into target pages; `log.md` records chronological ingest/update events ([Karpathy LLM Wiki Gist](https://gist.github.com/karpathy/442a6bf555914893e9891c11519de94f)).
- **The ~100-Source Scaling Cliff & Deterministic Graph Indexing (Verified):** Flat `index.md` navigation works surprisingly well up to ~100 sources / a few hundred pages without vector RAG infrastructure. Beyond that threshold, reading a monolithic index exhausts context windows and hides multi-hop relationships. Recent production patterns (e.g., Neo4j's `ki` CLI reference implementation) deterministically parse the Markdown folder into a **structure-and-link graph** (`HAS` hierarchy + `LINKS_TO` edges + full-text index) with **zero index-time LLM tokens**, exposing compact agent navigation verbs (`outline`, `search`, `get`, shortest-path, centrality, and deterministic seeded community detection) ([Neo4j — Scaling Karpathy's LLM Wiki](https://neo4j.com/blog/agentic-ai/scaling-karpathy-llm-wiki-graph/)).

## 3. Design Trade-offs: Flat Markdown vs. Vector RAG vs. Structure-Graph Wiki

| Pattern                                     | Index Cost                                  | Retrieval Precision                                     | Auditability & Git Diffs                                            | Scaling Ceiling                             |
| ------------------------------------------- | ------------------------------------------- | ------------------------------------------------------- | ------------------------------------------------------------------- | ------------------------------------------- |
| **Flat `llm-wiki` (`index.md` + `log.md`)** | LLM tokens on ingest; zero vector infra     | High up to ~100–300 pages                               | Native Git history, PRs, human-editable                             | Context-window bound on `index.md`          |
| **Naive Vector RAG**                        | Embedding compute + vector DB ops           | Prone to chunk-boundary loss & weak multi-hop reasoning | Opaque embeddings; hard to diff                                     | High corpus size, lower structural fidelity |
| **Deterministic Graph-Indexed `llm-wiki`**  | Zero LLM tokens to sync graph from Markdown | Multi-hop traversal + BM25/FTS + centrality             | Git Markdown remains source of truth; graph is derived & idempotent | Thousands+ docs shared across many agents   |

## 4. Failure Modes & Operational Hazards

1. **Link Rot & Orphan Drift:** Without automated relative-link checks and backlink indexing, LLM edits accumulate dead links, duplicate slugs, and unreferenced orphan pages.
2. **Provenance Blurring (Verified vs. Speculative Claims):** If LLM-synthesized summaries are not tagged with source URLs, retrieval dates, and explicit confidence/status labels, later runs treat prior LLM prose as ground truth (model-collapse feedback loop).
3. **Concurrent Multi-Agent Write Collisions:** Multiple scheduled agents editing a shared monolithic `index.md` create constant Git merge conflicts—solving this requires either **file-disjoint per-batch status files** (as used in this repository's `STATUS-lane*-b*.md` pattern) or deterministic index regeneration at merge/CI time.
4. **Inline Image & Binary Blindness:** LLMs cannot natively ingest Markdown with remote image URLs in one pass; workflows must localize attachments (`raw/assets/`) and inspect images in separate multimodal steps.

## 5. Benchmarks & Empirical Signals

- **Vectorless Structural Retrieval (Reported):** Industry analyses comparing graph/structure navigation against naive vector RAG cite benchmarks such as PageIndex's Mafin 2.5 reporting `98.7%` on FinanceBench vs. `~50%` for naive vector RAG, reinforcing that explicit hierarchical/link navigation beats flat chunk similarity on structured corpora ([Neo4j — Scaling Karpathy's LLM Wiki](https://neo4j.com/blog/agentic-ai/scaling-karpathy-llm-wiki-graph/)). _(Vendor/third-party reported figure; verify on repo-specific queries.)_

## 6. Cross-Platform, Local-First & Wasm Implications

- **Embedded Graph Index (`id-graph-v1` / SQLite FTS5 / Embedded Property Graph):** Instead of requiring a heavy JVM Neo4j server, a local-first Markdown wiki can derive its deterministic `HAS` + `LINKS_TO` + FTS5 index inside SQLite/libSQL (`turso-libsql.md`) or an embedded Rust/Wasm graph engine (see [`embedded-graph-databases-2026-ladybugdb-helixdb-post-kuzu.md`](embedded-graph-databases-2026-ladybugdb-helixdb-post-kuzu.md) for post-Kuzu options like `kyu_graph` and LadybugDB).
- **Collaborative Editing:** Pairing Git-backed Markdown with ProseMirror ([`prosemirror.md`](prosemirror.md)) and `agent-fs` ([`agent-fs.md`](agent-fs.md)) allows human real-time editing and agent PR/patch workflows over the same canonical tree.

## 7. Concrete Relevance to `developing-today/code`

- **Direct Mirror of Our Living Research Catalog & `Vault`/`Pages` (`#28273`, `#9097`):** `doc/living/research-catalog/` already embodies `llm-wiki` with file-disjoint batch trackers (`STATUS-lane*-b*.md`) to avoid concurrent-lane merge conflicts.
- **Actionable Next Step:** Build a deterministic, zero-token Rust CLI indexer for `doc/living/research-catalog/` and `id-graph-v1` that parses Markdown headings, YAML/bullet metadata, and relative links into a derived SQLite FTS5 + adjacency table (`HAS`, `LINKS_TO`, orphan detector, backlink generator, and auto-compiled `INDEX.md`) run in CI and inside `id`.

## 8. Primary Citations & Links

- [Andrej Karpathy — LLM Wiki Recipe (GitHub Gist)](https://gist.github.com/karpathy/442a6bf555914893e9891c11519de94f)
- [Neo4j — Scaling Karpathy's LLM Wiki with a Lightweight Graph (`ki`)](https://neo4j.com/blog/agentic-ai/scaling-karpathy-llm-wiki-graph/)
