# Pinned graph pages for #32433

An admitted app asks for one page through the existing graph.get grant.
Its arguments are `{ ref, query, limit, cursor }`. The first cursor is null.
The next request echoes the returned cursor. A null reply cursor ends the
projection. The requested ref identifies a trusted, preauthorized projection of
link descriptors, named targets or matching objects. The host fixes the order
when building the projection, so a new link, rebinding or search result cannot
move a cursor. Query text uses `links:<id>`, `names:<prefix>` or `search:<text>`.
Apps receive exact graph IDs. Reading the associated bytes needs its own grant.

The snapshot ID is the raw content hash of compact UTF-8 JSON for
`["id.graph.results/v1", query, orderedIds]`. The host supplies a private
projection and rechecks viewer, grant and visible membership on every page,
including the retained projection during offline replay. A matching hash alone
never grants access. A cursor binds position, query, limit, snapshot and the
host-derived policy for this admitted build. Only the host can provide a
projection or select resource ceilings. Keep the existing result, frame and
journal formats used for range reads. No live query endpoint or anonymous
catalogue listing is implied.

**Verified when** a browser recording session and native guest receive identical
ordered events and private journal references for links, names and search.
Offline playback must deliver the same bytes without an upstream and reject
changed policy, classification, grant, result or order. Simulated guests and
property tests compare all pages to the host's authorized projection, including
empty and partial final pages, and exercise byte and effect exhaustion.

---

## 2026-12-28T00-24-00Z Update — exercising the actual guest

The same Roc consumer runs under each ABI. It reads two IDs at a time,
returns only public-safe empty records and retains its cursor in a private
save. The host restores that save after the first page. The independent
cross-runtime oracle uses the same synthetic admission scope for the two
builds. The Chromium test computes its own module's SHA-256.

On a Linux Fleet executor, use the repository Roc and Zig versions and the
normal Explorer test dependencies including Chromium. From pkgs/id, run
both examples/roc-world/build-native.sh and examples/roc-web-wasm/build-host.sh.
Build examples/roc-world/test/pages/native.roc for x64musl and web.roc for
wasm32 with --wasm-memory=8454144. Export ID_GRAPH_PAGES_NATIVE and
ID_GRAPH_PAGES_WEB with the two absolute output paths. Run
`cargo test --locked --lib -p id-worlds --features sandbox-exec world_native::graph_pages -- --include-ignored`.
From pkgs/id-explorer run `node --test test/graph-pages.test.mjs` and
`node test/graph-pages-browser.mjs`.

The local projection resolver must fence permissions by their current
revision. Invalidate the snapshot grant if any change would hide membership
or a cursor. A projection ID confers no authority to read other bytes.
No public route or application-store activation changes in this work.
