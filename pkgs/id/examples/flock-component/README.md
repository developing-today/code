# Flock component contract experiment

This optional, standalone crate compiles the first typed WIT contract for the
flock experiment. It is deliberately outside the ID Cargo workspace and the
normal CLI dependency graph.

The `flight.run` export takes a start tick plus integer per-tick observations
and returns integer steering records in one bulk result. The host-side batch
validator accepts 1–256 contiguous observations and rejects empty, oversized,
noncontiguous and overflowing tick ranges before a component call.

Run the contract and validation tests from the repository root:

```sh
cargo test --manifest-path pkgs/id/examples/flock-component/Cargo.toml
```

The next slice is the actual host adapter: run this batch through the existing
core-Wasm Roc guest and the typed component guest using identical inputs, then
compare the returned tick records and malformed-input behavior. This contract
slice does not yet instantiate a component or claim runtime parity.
