# mcpx aggregation/proxy Rust pilot

This is a pilot-only comparison for #13669. The Go side uses the production
`internal/mcpserver.Server` protocol handler with a deterministic HTTP stub
backend; the Rust side implements the same JSON-RPC boundary, per-client
allowlist, stub fan-out, resource read, and prompt get. Both read one generated
config and call the same loopback stubs. This isolates the protocol/aggregation
hot path; it does not include the full daemon lifecycle, production config
loading, or a production cutover.

## Contract and workload

`../scripts/rust-pilot/workload-v1.json` fixes the request classes, payload
sizes, per-client policy, transport coverage and 1/10/50-client load points.
`replay.py` compares outer JSON with key-order canonicalization while preserving
all string values exactly, then runs 500 warmup and 10,000 measured requests per
load point against Go and Rust separately on the same host. Throughput timing
starts only after every client finishes warmup. The tool-call p99 oracle pools
all `tool-*` request classes; per-class p50/p95/p99 remain in the report.

The current pilot implements HTTP only, while the registered workload requires
stdio and HTTP. The report therefore marks threshold results as
`not-evaluable-transport-gap`; the exploratory HTTP comparison cannot be used
as the pre-registered accept/reject result. The report also records CPU time,
peak RSS, cold start, binary size, source commits and the workload hash.

The decision uses the thresholds registered in
[`doc/2026-11-30T04-26-27Z_design_mcpx-rust-pilot-definition/README.md`](../../../doc/2026-11-30T04-26-27Z_design_mcpx-rust-pilot-definition/README.md):
adopt at 2x throughput or 40% lower tool-call p99 with RSS <=1.25x; reject
below 1.25x throughput and below 15% p99 improvement; otherwise permit one
extension only.

## Remote verification

From `pkgs/mcpx`, build both binaries and run the contract replay on one Fleet
Actions runner:

```sh
go test ./rust-pilot/go-reference -count=1
go build -o target/rust-pilot-go-reference ./rust-pilot/go-reference
cargo test --locked --manifest-path rust-pilot/rust/Cargo.toml
cargo build --locked --release --manifest-path rust-pilot/rust/Cargo.toml
python3 -I scripts/rust-pilot/tests/test_replay_contract.py
python3 -I scripts/rust-pilot/replay.py --go-bin target/rust-pilot-go-reference \
  --rust-bin rust-pilot/rust/target/release/mcpx-rust-pilot --contract-only
```

The full pre-registered comparison uses the same binaries and replay command
without `--contract-only`; it runs 500 warm-up and 10,000 measured requests at
each of 1, 10 and 50 clients.

The replay has no external credentials and starts only loopback stub servers.
Its test-only client identity and policy do not alter mcpx production config.
