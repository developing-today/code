# Editing one private graph document on two machines

[Session requirements](https://github.com/developing-today/code/issues/32507) and
[the distinct machine test](https://github.com/developing-today/code/issues/34280)
extend [the private graph editor](../2026-12-27T21-07-00Z_feature_graph_editor/2026-12-27T21-07-00Z_feature_graph_editor.md).
The existing loopback tests cover the browser protocol. This test also
checks what happens when the authority and the guest cannot share memory,
a signing key, a database, a browser origin or a network listener.

Both machines use the same built app, a separate Chromium process and
a private loopback browser bridge. The guest reaches the authority only
through encrypted iroh QUIC on `relay.security.cab`, the operator entry
in [the relay contract](../../pkgs/id/contract/iroh-relay-ping-hosts.v1.json).
The proof uses a minimal endpoint without IP transports or a public
discovery service. It configures only that relay, verifies the home
relay and binds every exchange to the independent peer key.
The direct-IP entry point still refuses any relay address.

An authenticated test channel synchronizes the two drivers and refreshes
signed directory hints. It compares hashes of the Linux kernel boot IDs
and of each verified replica's cursor and content. All editor proposals,
author proofs, receipts and catch-up pages go through the existing session
carrier. Only the local test process can request a signature. The remote
browser cannot request a signature from the authority's editor.

**Verified when** the two independent machines accept the same signed
head at version 4. The guest writes a live edit, disconnects and types a
pending edit. The host adds two edits. On rejoin the guest receives only
batches 1 and 2 and both existing editor instances display `draftabc!`.
Closing the host must take both pages offline. Reopening the authoritative
redb file and the guest's own redb file must reproduce both pages' final
content, version and signed cursor. The driver must reject a second
process on the same kernel.

## Run on two Fleet Actions machines

Use two disposable Linux jobs at the same commit. Start each with
`--hide-logs`. A sparse checkout of `pkgs/id` and `pkgs/id-explorer`
suffices. Use the pinned Rust toolchain, Node 24, Bun and Chromium.
In each runner, start at the repository root and prepare the app.

```sh
set -eu
(cd pkgs/id-explorer && npm install --no-save --no-package-lock --no-fund --no-audit &&
  node node_modules/playwright-core/cli.js install --with-deps chromium --only-shell)
cd pkgs/id
(cd web && bun install --frozen-lockfile && bun run build)
export CARGO_TARGET_DIR=/tmp/graph-target CARGO_PROFILE_DEV_DEBUG=0
cargo build --locked -p id-web --example collab_graph_authority
cargo test --locked -p id-web --example collab_graph_authority
cargo test --locked -p id-web --lib collab::graph::carrier::tests
```

Use `host` on the first runner and `guest` on the second. In `pkgs/id`,
prepare a new identity on each. Use a fresh, previously absent directory
for each repeat. Keep the same environment on that runner for the run.

```sh
export ID_GRAPH_NODE_DIR=/tmp/graph-proof-1
export ID_GRAPH_EDITOR="$PWD/web/src/test-fixtures/fold-graph-editor.ts"
export ID_GRAPH_AUTHORITY=/tmp/graph-target/debug/examples/collab_graph_authority
node web/scripts/collab-graph-nodes.mjs prepare "$role"
```

Give each runner only the other runner's `INTRO` payload through the
trusted Fleet controller. The introduction contains public keys and,
for the host, a session identifier and snapshot signature. Never transfer
the private identity file. Start the host first and the guest promptly
in parallel. A run consumes the local identity file.

```sh
node web/scripts/collab-graph-nodes.mjs run "$role" "$peer_intro"
```

Require both exit codes to be zero and compare the two reported heads.
Retain the commit, two runner IDs, versions and ranges. Close both
sessions. An unavailable relay or a missing peer fails the test.
