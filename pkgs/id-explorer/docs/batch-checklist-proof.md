# Checklist batch boot proof

On Fleet, use the staged owned player from the same build as the test.
Run from `pkgs/id-explorer` with the worker's Roc runtime present in the
checkout. The proof requires both `catalog.json` and
`apps/checklist-web.wasm` and fails if the catalog pin differs.

```sh
ID_OWNED_PLAYER=/tmp/owned-32438 node --test test/batch-checklist-proof.mjs
```

This integration test runs the internal batch transport in process. A
request counts one client call to the batch server. The server reads the
module through the verified chunk source. Internal manifest, group and
chunk pulls are storage operations within that request. The test counts
module bytes read by the source independently of client payload metering.

The cold batch includes the catalog, a test-only signed admission and the
module twice under distinct request IDs. The server withholds a prefetch
input until an isolated worker has produced the first view, records and
snapshot. An implementation that waits for prefetch before booting fails.
A fresh worker restores the snapshot and applies the delivered add and
check commands. A missing ref and a classification denial each retain
their own journal entry. Offline playback must reproduce both runs
without invoking the batch server.

The second case creates valid public inventories until a real Bloom
filter indicates that the client holds the absent module. The client
must fetch that module exactly once in a single delta before booting.
A subsequent request declares the verified release closure and must
produce the same first view with zero transferred payload bytes.

All keys are ephemeral and scoped to the fixture. The test registers no
public route and grants no publication authority. Node worker results
verify guest state and first-view production. Browser paint and user
interaction belong to the separate staged browser checks.
