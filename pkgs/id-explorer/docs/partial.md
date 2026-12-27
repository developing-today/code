# Partial graph sync

`syncPartial` reconciles one pinned #32483 graph file through bounded
#32484 pulls. A trusted host supplies the descriptor ID, descriptor, a
viewer-scoped store, an authorization callback and a discrepancy sink.
An independent `expectedHash` can pin signed bundle bytes separately from
their transport descriptor. The caller chooses the source. A peer has no
authority to change the pin. Omitting `pull` requests offline verification.

## Local addressing and transfer

`partialStore(store)` adapts a get/set store to the #32483 tree reader and
writer. Node and file descriptors live under graph IDs, while raw bytes
and chunks live under their payload hashes. The same keys work for bundle
extraction, durable uploads and reconnect catch-up.

1. Verify the outer descriptor and account grant. Compare the root ID
   with locally held, verified nodes. If a previous batch left only
   whole bytes, generate local chunk candidates from them. Only entries
   reachable from the pinned root are eligible.
2. Traverse changed paths by their exact node IDs. Matching roots and
   groups need no metadata transfer. Independently check each local leaf
   against its declared size and digest, including inside shared groups.
   A matching root alone cannot establish that no chunk was evicted.
3. Request missing or damaged nodes and chunks by the object ID and
   position. Never expose a request for a bare leaf hash. Bound each frame
   to 44 KiB. A complete, verified node or chunk is a durable checkpoint.
   Repeated hashes and unchanged leaves can be reused across positions.
4. Verify the full assembly using the original CDC reader, including
   boundary checks and the whole-content commitment. Only then publish
   the complete file and return its bytes. A repaired signed bundle must
   still pass #32487 signature, scope and extraction checks.

The host rechecks permission around transfer and before writes. Use a
separate store per account and classification, with the same policy on
subsequent local reads. The default decoded object limit is 64 MiB.
By default the bandwidth budget reserves an additional MiB for metadata.
The caller may set both limits. Counters separate payload bytes, metadata
bytes and reused chunks. An interrupted pull retains its full requested
byte reservation when actual receipt is unknown.

## Resume and failure

One invocation makes one attempt. A transport interruption propagates to
the owning drain without an internal retry. On restart, use the same
scoped store and descriptor. Revalidate held chunks and restart any
incomplete fragment sequence at the beginning of its chunk. Offline
missing data yields `not-held`. Peer sync uses the same mechanism.
Set-reconciliation protocols such as IBLT or negentropy remain future work.

A conflicting recorded hash, invalid transfer commitment or incorrect
final assembly stops with `error.code === "discrepancy"`. The private
record identifies the object, manifest, expected hash, observed hash when
available, reason, index and observation time. It records a local
observation without attributing a signer or claiming a custody path.
The host links it to any applicable #32473 evidence. Never publish the
record or expose it across account boundaries.

The durable marker key starts with `PARTIAL_DISCREPANCY` and includes the
object ID and expected hash. It is written before notifying the sink.
A repeated call returns the stored record without another pull or report.
Concurrent notifications are joined within a scoped store instance.
Adapters sharing one backing store across processes must serialize that
pin. A failed sink leaves the marker available for inspection and the
failure on the exception cause. Keep these records when discarding
bundle transfer scratch space. Investigation or a newly authorized pin
must precede further transfer after a discrepancy.
