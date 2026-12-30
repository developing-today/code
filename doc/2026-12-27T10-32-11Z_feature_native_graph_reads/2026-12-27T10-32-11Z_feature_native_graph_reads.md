# Native graph range reads

[#32484](https://github.com/developing-today/code/issues/32484) calls for
the same response on web and native hosts. The internal Rust adapter in
`id-worlds` runs one admitted range through the native worker's existing
`WorldProgram` wants and participant-zero system-event interface. It uses
the [existing protocol](../../pkgs/id-explorer/docs/large-read.md), including
the chunk manifest, graph IDs, host frame size and retained bindings.

The caller pins a descriptor and policy for one exact public grant. It
owns the local authorization check and the bounded transport. Each pull
specifies only object ID, kind, index, offset and count. An interruption
restarts the current unit at offset zero once. The host withholds all
bytes until that unit passes verification. Replay needs a retained journal
and current local authorization. It takes no transport. No default provider,
network route or native install permission changes.

## Verified when

The compiled Rust tests should consume a multi-frame chunk, reproduce the
guest events and journal of the web implementation byte for byte, reject
corrupt and incomplete data before delivery, and show that a small range
only transfers its covering chunks. The tests should also interrupt a
transfer, replay offline and reject a withdrawn grant.

---

## 2026-12-27T10-39-00Z Update on Fleet checks

Run the Rust tests on the pushed branch with the pinned Rust toolchain,
Node and the sibling `pkgs/id-explorer` checkout. The cross-language test
uses the real JavaScript writer and web pull adapter for its oracle.

```sh
cd pkgs/id
cargo test --locked -p id-worlds --lib world_native::graph_reads -- --include-ignored --nocapture
```

The additional guest test requires an x86-64 Linux runner with Landlock,
the pinned Roc and Zig tools, and the native worker build dependencies.
It launches a statically linked Roc guest under the existing OS sandbox.
Run it from `pkgs/id` in a separate step.

```sh
source examples/roc-toolchain.sh
bash examples/roc-world/build-native.sh
export ID_GRAPH_NATIVE_GUEST="$(mktemp -d)/graph-read"
(cd examples/roc-world/test && "$ID_ROC_BIN" build graph-read.roc --target=x64musl --output="$ID_GRAPH_NATIVE_GUEST")
cargo test --locked -p id-worlds --features sandbox-exec --lib world_native::graph_reads::tests::test_roc_native_worker -- --ignored --nocapture
```
