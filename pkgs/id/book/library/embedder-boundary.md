# The embedder compatibility boundary

Source: [pkgs/id/tests/embedder_boundary.rs](https://github.com/developing-today/code/blob/main/pkgs/id/tests/embedder_boundary.rs) is the consumer fixture; [pkgs/id/src/graph/](https://github.com/developing-today/code/tree/main/pkgs/id/src/graph) and [pkgs/id/crates/id-core/src/portable_graph.rs](https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-core/src/portable_graph.rs) hold the code it calls.

The `id` facade (`pkgs/id/src/lib.rs`) declares 42 modules of its own code and 95 `pub use id_*` sub-crate re-export statements (94 `id_*::` statements plus feature-gated `pub use id_web as web`, 160 expanded items; see [The id facade crate](facade.md)), and none of them carried a compatibility promise. This chapter draws the first explicit one. Code outside the workspace that links `id` may rely on the paths below. Anything else at an `id::` path can still move without notice.

The boundary starts small on purpose: a headless, authorized read of a graph snapshot, and a renderer that consumes only a projection of it. The fixture is an integration test, so it sees the crate exactly as an outside embedder does. If a promised path moves, the fixture stops compiling, and the change has to be argued as a compatibility break.

## The promised surface

| Path                                                        | Promise                                                                                               |
| ----------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| `id::graph::GraphStore::open(root, inline)`                 | Creates or opens a collection. The root is the caller's authorized scope; nothing reaches outside it. |
| `id::graph::GraphStore::open_read_only(root)`               | Opens an existing collection without creating, migrating or writing it.                               |
| `GraphStore::insert(descriptor)`                            | Commits one descriptor whose dependencies are present and returns its content ID.                     |
| `GraphStore::snapshot()`                                    | Returns every descriptor, validated and bounded, as `Objects`.                                        |
| `GraphStore::query(request)` and `GraphStore::get(id)`      | Read without changing the collection.                                                                 |
| `id::graph::syntax::parse(text)`                            | Turns read-only MATCH text into the same request an app can build as JSON.                            |
| `id::graph::portable_graph::query::query(objects, request)` | Evaluates a request over a snapshot with no store, so a renderer can work from what it was handed.    |
| `portable_graph::{file, link, property}`                    | Build descriptors.                                                                                    |
| `portable_graph::{cid, validate, reference_pack}`           | Content IDs, descriptor validation and the serialized reference pack.                                 |
| `portable_graph::{Objects, MAGIC, MAGIC_V2}`                | The snapshot type and the pack format markers.                                                        |

The CLI's `id graph` family is a client of this same surface: its commands open a `GraphStore` and call these methods (see [The graph family](../reference/cli-graph.md)).

## Feature sets and dependencies

`id::graph` is not feature-gated, so it is present under the default features (`world-state`, `sandbox-exec`) and under any narrower selection that still builds the facade. The fixture runs under the defaults. The store links `rusqlite` with its bundled SQLite and keeps content bytes in a `blobs/` directory beside `graph.sqlite3`. A check that the boundary builds with `default-features = false` is not yet part of the fixture.

## Serialization versions

- A descriptor is canonical UTF-8 JSON. Its ID is `content/raw-blake3-256.` followed by the BLAKE3 hex digest of those bytes, so the same descriptor always has the same ID on every host.
- A file descriptor names its content by a separate content ID. Moving the bytes between inline and bucket storage changes neither the descriptor nor any link to it.
- A graph pack begins with a format line, `id.graph-pack/v1` or `id.graph-pack/v2`. A reader must check that line before anything else.

## Refusal semantics

The boundary refuses rather than guesses. Each of these is an error, never an empty or partial answer:

- a read-only open of a collection that does not exist (nothing is created);
- a write through a read-only handle (the collection is unchanged afterwards);
- MATCH text that would write, such as `CREATE` or `DELETE`;
- an unknown ID, or a string that is not an ID;
- a snapshot past 100,000 descriptors or 64 MiB, and MATCH text over 16 KiB;
- a descriptor whose stored bytes no longer hash to its ID.

## What the fixture checks

1. A writer fills a collection with three notes, two links and one property.
2. A headless reader opens it read-only, takes a snapshot, and runs one query. The pure evaluator over the snapshot returns the same rows as the store.
3. The embedder projects the rows into label and relation triples, and the renderer turns only those into text.
4. A filtered read with a property condition returns only the matching link.
5. The snapshot serializes to a reference pack that names its format version, and every descriptor revalidates to its own ID.
6. The refusals above, for the cases a small fixture can reach.

## Not yet promised

The rest of the facade, including events, sync, worlds, the did-it view and the web server, stays outside the boundary until each has its own consumer fixture. The #2031 first-app PoC (#3790) has since landed in `pkgs/id/tests/first_app_poc.rs` (documented in [pkgs/id/examples/first-app-poc/README.md](https://github.com/developing-today/code/blob/main/pkgs/id/examples/first-app-poc/README.md)) directly over `EventStore`, `id::didit` (#3788), and `id::idset` (#3789); extending this promised compatibility boundary beyond `id::graph` to those surfaces remains future work under #23180.

## Living specifications and CI contract

- Embedder capability contracts and guest-host boundaries follow the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md), [Plaza ABI v1](../../examples/roc-world/ABI.md) (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`), [Web Wasm ABI v1](../../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and the native `x64musl` and `arm64musl` 3-callback [`roc-stdio`](../../examples/roc-stdio/platform.roc) platform (`roc_init`, `roc_update`, `roc_view`).
- Scheduled checks and automation cadences are tracked in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md) and governed for producer handoff by [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) (flat `r3` contract), with workspace verification wired in [id-check.yml](../../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`, `5`–`60` minute per-job timeouts) and [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`).
