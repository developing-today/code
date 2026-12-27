# Trusted web Brotli decoder

This standalone Rust workspace uses the decompressor and allocator versions
locked by `pkgs/id/Cargo.lock`. The module is a host dependency of the
internal web bundle extractor and has no guest-facing entry point.

Build and verify on Fleet from this directory with the pinned Rust toolchain,
the `wasm32-unknown-unknown` target and Node.

```sh
cargo build --locked --release --target wasm32-unknown-unknown
export ID_BROTLI_WASM="${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/id_brotli_decoder.wasm"
sha256sum "$ID_BROTLI_WASM"
node --test decoder.test.mjs
```

Keep the verified module digest in the trusted host release. Pass the module
bytes and that independent lowercase SHA-256 pin to
[`createBrotliDecoder`](../brotli-decoder.mjs). Supply the returned async
`decodeBrotli` callback to the trusted extractor. Never accept a decoder URL,
pin, module or callback from a guest, peer or bundle. The Fleet tests derive
the pin from their own build solely to exercise that artifact.

Each call instantiates the verified importless module in fresh memory. The
linker caps linear memory at 128 MiB including the history window. The
adapter checks the declared maximum before instantiation. The Rust and JS
boundaries both cap compressed input at 40 MiB and output at 24 MiB. The
decoder receives exactly the output slice promised by the manifest and must
consume one complete stream with that exact output length. A failure
discards the instance. The extractor still checks the decoded item digest
and verifies authorization before installation.
