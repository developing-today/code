# Partial repair of signed bundles

The private receiver in [bundle-repair.mjs](../graph/bundle-repair.mjs)
uses the [canonical bundle](bundles.md) unchanged. The publisher chunks
the entire encoded container, including framing and the canonical manifest,
using the [shared object model](chunk-object-model.md).

```js
const tree = await storeChunkedObject([bundle.bytes], partialStore(origin), {
  maxBytes: 40 << 20,
  expectedHash: bundle.hash,
});
```

The release pins the signed bundle hash and the transport tree descriptor.
The transport tree ID differs from the bundle graph ID. Both descriptors
refer to the same encoded bytes. The assembly receipt authenticates the
bundle hash. It does not establish a peer's custody or grant read access.

## Receiver

The trusted host supplies the pinned tree, expected hash, receipt, trust
policy and authenticated account store. Provide a separate dedicated
workspace per pending transfer. A custom bundle uses the same opaque
scope for that workspace and for the extraction policy.

```js
const scratch = createBundleScratch(scope);
const result = await repairBundle({
  tree,
  hash,
  receipt,
  trust,
  scope,
  scratch,
  store,
  authorizeTransfer,
  authorize,
  pull,
  report,
  signal,
  budget,
});
```

- `authorizeTransfer({object, hash}, scope, signal)` must explicitly permit
  the entire pinned transfer for this viewer. The origin independently
  checks access on each pull. Do not approve transfer of a custom bundle
  containing any unauthorized entry.
- `authorize({object, file}, scope)` applies the existing per-member
  extraction policy. Signature, trust, audience, bounds, codec, member
  hashes and nested chunk commitments remain mandatory.
- `pull` is the private fragment source from the
  [large-read protocol](large-read.md). Omitting it requires every chunk
  to be available locally. The receiver has no full-download fallback.
- `budget.wireBytes` bounds the encoded container, up to 40 MiB.
  `budget.bandwidthBytes` bounds metadata and data transfers together.
  Decoded members retain the bundle's independent size limits.
- `report` receives a private provenance discrepancy record. Keep the
  scoped store's discrepancy markers across restarts. An unresolved
  mismatch stops further automatic pulls for that pin.

An existing transfer tree can be staged through `partialStore(scratch)`.
Alternatively, supply a previously held container as `held` on the first
call. The receiver chunks those local bytes as reuse candidates. The host
owns and discards that input buffer. Only the independently pinned target
determines the output. The result contains extracted IDs, a manifest, the
verified bundle hash and measured transfer counters.

A transport interruption returns control to the host. Reuse the workspace
with a fresh authorization check to resume. An access abort discards even
an interrupted workspace. Clear it when abandoning a transfer. After
success or terminal failure the receiver clears its container bytes,
metadata and transfer chunks. Only individually verified members and their
own chunk trees are installed for offline reads under current policy.
A failed install may leave previously verified members in the account
store. Treat extraction as complete only on success.

## Fleet verification

Run `node --test test/graph-bundle-repair.test.mjs test/graph-bundle.test.mjs`
under the repository's Node 24 environment from `pkgs/id-explorer`. The
repair tests measure actual source bytes for one damaged chunk and a
changed root, then verify offline reproduction after deleting the bundle.
