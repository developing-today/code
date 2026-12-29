# Namespace claim keys

The private authority supplies a trusted, release-pinned
`WebAssembly.Module` to `namespaceNormalizer(module)` from
[index.mjs](index.mjs). Reuse the returned synchronous function across
claims, reservations and verification records. It accepts only the raw
string. A claimant can never supply the module, a skeleton or a key.
Reject a claim on any error. The module has no imports and a 4 MiB
linear memory limit.

The #32490 implementation of #32434 §1 produces three fields.

- `raw` preserves the exact Unicode display string.
- `normalized` is the uniqueness key. Apply NFKC, Unicode lowercase
  and NFKC again. Bound both spellings to 256 UTF-8 bytes each. The
  normalized segment admits letters, numbers, combining marks, dots,
  hyphens, underscores and the explicit invisible variants in
  [src/lib.rs](src/lib.rs). Require at least one visible letter or
  number. This excludes qualified strings, path separators, bidi overrides
  and controls even if introduced by compatibility mapping.
- `skeleton` is a comparison key for the established-name screen. Ignore
  the listed invisible characters for this comparison and map digit one
  and Cyrillic palochka to Latin ell before applying the pinned UTS #39
  skeleton. Allow up to 2,048 UTF-8 bytes for expansion. These collisions
  alone do not determine eligibility. The trusted claim authority checks
  age, activity and matching verification separately.

Build on Fleet from `pkgs/id-explorer` with the pinned Rust toolchain
and the `wasm32-unknown-unknown` target.

```sh
cargo build --locked --release --target wasm32-unknown-unknown --manifest-path graph/namespace-unicode/Cargo.toml
export ID_NAMESPACE_WASM="${CARGO_TARGET_DIR:-graph/namespace-unicode/target}/wasm32-unknown-unknown/release/id_namespace_unicode.wasm"
node --test test/namespace-unicode-proof.mjs
```

The test logs its build digest. The host must bind the module to the
trusted release independently. Treat changes to Unicode data, the Rust
toolchain or this mapping as a registry migration. Check for changed keys
and collisions before switching a running server.
