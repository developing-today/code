# Verified graph reads

This is an internal protocol. It registers no public route or guest
permission. The trusted host resolves an authorized, pinned chunked file
descriptor and creates one `createGraphStreamHost` per run. A grant must
cover the descriptor, the app and the viewer. The host supplies an opaque
policy identifier specific to that authorization context. The host and
the storage service independently check access before reads. The host
checks again after asynchronous reads and before delivery. A digest or
cursor is never a grant.

## Pulling a range

`open({ object, file, start, end })` uses a half-open byte range. The default
is the whole object. Opening does no I/O. Each `next(effectId)` produces
one result for an outstanding guest request. The result carries the pinned
descriptor ID, whole-content ID, absolute byte offset, payload length,
base64 data and a final flag. The data contains at most 44 KiB of raw
bytes. An empty range emits one empty final result. Close the handle when
the guest discards it. A closed or concurrently pulled handle refuses.

A native JavaScript host can use `createPullSource` directly. The private
D1/R2 adapter is `graphChunkSource`. The fetch adapter uses the same source
through `pullResponse`. Each stateless GET carries exactly five parameters.

| Parameter | Meaning |
| --- | --- |
| object | Pinned graph descriptor ID |
| kind | manifest, group or chunk |
| index | Zero for the manifest, otherwise group or absolute chunk ordinal |
| offset | Byte offset within the selected metadata node or chunk |
| count | Maximum metadata bytes or exact fragment bytes, at most 44 KiB |

The server derives the requested entry from the authenticated descriptor
and two-level manifest. It never accepts a storage key from the caller.
The entity body is uncompressed binary. Every response includes
`x-id-index`, `x-id-offset`, `x-id-length` (complete node or chunk) and
`x-id-hash` (graph descriptor ID for metadata, raw hash for a chunk).
The web adapter refuses redirects, content encodings, incorrect lengths
and oversized responses.

The first metadata fragment declares the complete node length. The host
checks it against the pinned file or group size bound and remaining transfer
budget. Before allocating the node, the host reserves any bytes beyond one
frame against the shared in-flight limit. This reservation stays with that
read until close. Subsequent fragments must agree on the exact ID, ordinal
and length and start at the next expected offset. Only a fully reassembled
node that verifies against the pinned graph ID and canonical encoding may
select child entries. An interrupted node restarts once from offset zero.

The client verifies only the manifest groups needed for this range. A
private accumulator checks frame identity, continuity, length and whole
chunk digest. The object verifier also checks the CDC boundary and, on
a full read, the whole-content hash before releasing the final chunk.
Only then may the client slice a covering chunk for the guest. The next
chunk waits until a guest pull needs it. One interrupted transfer retries
the current chunk from offset zero with a fresh accumulator. A second
interruption, invalid data, cancellation or revoked grant stops that read.
Previously verified chunks never restart on that retry.

## Budgets and playback

The host requires limits for object size, open reads, in-flight payload
bytes, aggregate bandwidth, retained output and effect count. Reservations
precede I/O. Unknown bytes after interruption consume the full fragment
reservation. Metering separates successful data and metadata body bytes
from the total charged, which excludes HTTP headers. The payload window
does not bound total engine heap. The enclosing execution worker remains
responsible for runtime memory, fuel, cancellation and wall time.

`page` takes a canonical host query, bounded count, optional immutable
snapshot and previous cursor. The source returns ordered graph IDs and
an opaque continuation. The cursor checksum binds query, count, policy,
snapshot and continuation. It detects accidental cross-context reuse.
The source must authorize and validate the continuation independently.

`finish()` returns the run's private records in completion order. Each
extends the retained effect fields `id`, `ref` (payload digest) and `bytes`
with the exact request binding and offset. Only delivered bytes are kept.
Pass a trusted historical journal as `replay` to read without calling either
source. Local policy still applies. Missing, extra, reordered, changed or
corrupt answers fail playback. This does not certify a score. Production
journal signing, native platform bindings and guest launch are separate
integration work.
