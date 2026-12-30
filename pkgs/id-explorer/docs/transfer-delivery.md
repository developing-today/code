# Authorized transfer delivery

`deliverTransfer(host)` runs one private batch across the existing graph
transports. The host owns both sides of this adapter and must pin the
policy version independently, bind the store and cache authority to the
current principal and abort in-flight work on a session change. There is
no public endpoint or new guest capability.

Supply the resolved `policy`, `expectedVersion`, policy `authority`, and the
numeric `inputs` used by the strategy engine. These are client bandwidth
in bytes/ms, latency and overhead in ms, parallelism, server load, projected
assembly time in ms at that load and the projected bundle compression ratio.
Each unique item has a pinned `object`, `file` and expected compression
`ratio`. Include the committed chunk `count` for CDC files and mark
already compressed media with `compressed`. The host's
`authorize({ object, file }, signal)` must return `public` or `scoped`.

## Negotiation and dispatch

The optional #32486 `summary` and authenticated `cache` context identify
possible hits. An omission requires local digest verification in the
host's scoped `store`. A chunked hit must also reproduce offline through
#32491. Evicted or damaged holdings join the actual miss set. Only those
misses can contribute to the cost input arrays.

- Individual delivery uses #32485 with the pinned source callback
  `source({ object, file }, signal)`. It retains the batch verifier and
  charges the entire binary response including framing.
- A reusable candidate supplies the trusted release index and descriptor
  from #32487, its receipt, pinned `trust`, `edgeHot` and, for a hot edge,
  `edgeBandwidth`. The index must fit entirely inside the authorized public
  request. Coverage uses miss bytes and waste uses the compressed lengths
  of already-held members. An optional host-owned `edge: { cache, key }`
  performs a read-only lookup on selection. Without a cache, or on an
  explicit miss, delivery uses `bytes` or lazy `load(hash, signal)`.
  Delivery checks the index against
  the pinned bytes, serves and extracts the signed bundle and sends the
  uncovered remainder through the same batch path.
- Custom delivery fetches only missing items and uses #32487 assembly
  with host-supplied `bundle` options for session scope, signer, trust and
  target. Both bundle paths retain the codec, signature, membership,
  classification and size checks. A trusted browser decoder can be
  supplied through `decodeBrotli`.
- For a single CDC miss the host can provide a verified source manifest
  index as `tree`. Otherwise the adapter inspects the local tree. A
  selected partial uses #32491 with the host's authorized #32484 `pull`
  and discrepancy `report`. Differences count missing chunk data.
  The wire counter also includes fetched metadata.

## Measurement

The required #32474 `meter.observe` receives one decision per plan,
including an empty plan or a failure. Counts cover downstream transport
bytes, excluding the upstream summary and host-local storage reads. A
synchronous `onBytes(length)` hook can audit releases independently. The
bandwidth ceiling is shared across a reusable bundle and its residual
batch. Output limits include duplicate members.

The return value is `{ decision, observed }`. Observation failure leaves
the original outcome intact and calls `onMeasurementFailure` when supplied.
On a transfer error the adapter records the bytes released so far with
`completed` false, then propagates that error. Invalid requests rejected
before a strategy is selected have no decision. Routine observations omit
names, private hashes, scope identities, receipts and payloads. The
[transfer meter](transfer-meter.md) describes the separate public
digest allowlist and opt-in network observations.
