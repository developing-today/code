# GraphBLAS Semiring Analytics & Petname Namespace Precedents

- **Date**: `2026-12-11`
- **Annotates**: `doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md` — §2 (GraphBLAS Deep Dive & Semiring Mapping to ID Analytics, `IDEA-0442`) and §7 (Human Namespaces Over IDs: Zooko's Triangle + Stiegler/Spritely Petname Architecture, `IDEA-0009`, `IDEA-0019`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Provenance**: All external primary source URLs live-verified HTTP 200 on `2026-12-11`. Frozen Phase 1 track documents are never edited; this supplement adds sourced primary references and concrete ID design annotations (`B4`–`B6`).

## 1. GraphBLAS Sparse Linear-Algebra Analytics (`IDEA-0442`)

Track B §2 defines a strict 3-tier boundary separating OLTP triple updates (`redb`) from sparse-matrix analytics over `SuiteSparse:GraphBLAS`:

- **[GraphBLAS Forum](https://graphblas.org/)** and **[SuiteSparse:GraphBLAS](https://github.com/DrTimothyAldenDavis/GraphBLAS)**: Express graph traversals as sparse matrix-matrix (`MxM`) and matrix-vector (`MxV`) products over algebraic **semirings** (e.g., `(ANY, PAIR)` Boolean BFS, `(MIN, PLUS)` shortest paths, `(PLUS, TIMES)` PageRank/influence) with native **structural masking** (`GrB_mxv(..., Mask, ...)`).
- **Capability-Masking Alignment**: GraphBLAS structural masks naturally enforce caller visibility boundaries _during_ traversal if the mask vector/matrix is materialized strictly from the caller's authorized capability frontier before invoking the kernel—ensuring unauthorized edges are neither traversed nor reflected in degree/centrality outputs.
- **Boundary Discipline**: Because SuiteSparse:GraphBLAS operates over dense/compressed sparse row (`CSR`/`CSC`) integer-indexed snapshots rather than arbitrary string triples, it belongs strictly in batch/derived analytics planes (`Tier 3`) fed by cold/watermarked snapshots rather than inline inside OLTP `WriteTransaction`s.

## 2. Petname Systems & Zooko's Triangle (`IDEA-0009`, `IDEA-0019`)

Track B §7 resolves human-friendly world entry (`"enter the chess world"`) without a global ICANN chokepoint by combining self-certifying cryptographic keys, user-local petnames, and optional signed curator edge names:

- **Marc Stiegler, [_An Introduction to Petname Systems_](http://www.skyhunter.com/marcs/petnames/IntroPetNames.html)**: Splits naming into three distinct roles that must never be conflated in UI: (1) **Keys** (globally unique, secure, not human-meaningful), (2) **Nicknames / Edge Names** (self-asserted or curator-suggested, human-meaningful, not globally unique), and (3) **Petnames** (bidirectional 1:1 local bindings chosen by the user—both human-meaningful and locally secure).
- **Spritely Institute, [_Petnames: A Humane Approach to Secure, Decentralized Naming_](https://spritely.institute/static/papers/petnames.html)**: Extends Stiegler's model to social/federated graphs via **edge names** (names proposed by trusted contacts or curators, visually distinct from the user's own confirmed petnames) so newcomers can discover `"chess"` through a trusted upstream opinion while immediately pinning their own local petname on first visit—preventing silent upstream target flips!

## 3. Concrete ID Design Annotations (`B4`–`B6`)

- **B4 — Materialize capability masks before GraphBLAS CSR projection**: Never pass an unmasked multi-tenant adjacency matrix to a shared analytics kernel and filter results afterward (which leaks unauthorized path existence via centrality/reachability scores). Construct the caller-cohort capability mask first, then run masked `MxV`/`MxM` over watermarked snapshots.
- **B5 — Keep Keys, Edge Names, and Petnames visually and structurally distinct in `id.ns.*/v1`**: Surface a clear provenance indicator whenever a target resolves via an unpinned curator edge name vs. a locally pinned petname, and alert explicitly if a curator's edge name flips to a new `target_world_id` (anti-silent-hijacking).
- **B6 — Avoid licensing traps when wrapping `SuiteSparse:GraphBLAS` in Rust**: Track B §1 notes CC-BY-NC-4.0 wrapper hazards in third-party bindings; bind directly against Apache-2.0 `SuiteSparse:GraphBLAS` C headers behind an optional feature-gated analytics crate so core `id-store` stays 100% pure Rust and permissively licensed.

## 4. Verified Primary Sources

- GraphBLAS Forum & Specification: <https://graphblas.org/>
- SuiteSparse:GraphBLAS (`DrTimothyAldenDavis/GraphBLAS`): <https://github.com/DrTimothyAldenDavis/GraphBLAS>
- Marc Stiegler, _An Introduction to Petname Systems_: <http://www.skyhunter.com/marcs/petnames/IntroPetNames.html>
- Spritely Institute, _Petnames_: <https://spritely.institute/static/papers/petnames.html>
