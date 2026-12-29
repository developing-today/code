# Reading local graph files in a private native turn

For #32432, let an admitted native application inspect a file already in the
[ordered cache](../../pkgs/id-explorer/graph/ordered-reads.md). Keep the
[private launch](../2026-12-28T14-41-39Z_design_native_graph_dispatch/2026-12-28T14-41-39Z_design_native_graph_dispatch.md)
and the caller's existing access checks. A cache hit supplies only bytes.

The trusted host gives `NativeProgram::dispatch_cached_graph` an existing
`OrderedCache` handle, an admitted `Launch` and an independent `Grant` with
a pinned file descriptor. Set `Grant.policy` to the same account, server
and eligibility epoch token used as `scope` by the native ordered reader.
Rotate that token when eligibility changes. The host owns the store and
must check the current viewer, grant, cancellation and deadline in `active`.
It supplies effective classifications for both the descriptor and its content.

The worker can request the descriptor ID or raw content ID. After the
normal request and budget checks, look up exactly one public binary row
by the pinned content hash in that scope. Check the binary tag and exact
size before copying the payload. The scalar reader verifies the hash and
rechecks authorization on delivery. A miss or invalid row yields a private
refusal. Never resolve names, fetch upstream, populate the cache or change
retention. Keep the journal and receipt private. Use
`NativeProgram::replay_graph` with the current grant for offline replay.
It takes no cache handle.

## Verified when

Check the cache reader against the native host's JSON keys and binary
encoding. A real Core Graph worker should display identical text for
both ID forms, refuse missing, malformed, corrupt and out-of-scope rows,
and replay after the cache is gone. A withdrawn grant or missing
classification must withhold the result.

Run the targeted tests on an x86-64 Linux Fleet runner with Landlock and
the pinned Roc, Zig and Rust toolchains.

```bash
cd pkgs/id
source examples/roc-toolchain.sh
bash examples/roc-world/build-native.sh
export ID_GRAPH_CORE_NATIVE="$(mktemp -d)/core-graph"
(cd apps/core-graph/program && "$ID_ROC_BIN" build main.roc --target=x64musl --output="$ID_GRAPH_CORE_NATIVE")
cargo test --locked -p id-worlds --features sandbox-exec --lib world_native::graph_dispatch::tests::test_cached_graph -- --include-ignored --nocapture
```
