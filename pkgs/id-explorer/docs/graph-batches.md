# Host batch reads

The trusted caller supplies the endpoint, policy, scoped object store,
authorization callback and resolution context. These modules register no
public route. A guest cannot choose an upstream or present a cache hint.
The server adapter validates the #32486 wire summary against its own
authority with `cacheMembership` before passing the resulting predicate
to `serveBatch`. The transport must preserve the scope across both calls.

## Request and response

`loadBatch` sends one request with the policy, optional wire summary and
an ordered list of unique request IDs. Each row carries validated
`graph.get` args and a boot, soon or prefetch priority. Within this
policy the server resolves each distinct request once. It checks each
request before resolution and checks each successful descriptor again.
Only an authoritative resolver may report authoritative-missing.
A disconnected upstream yields not-held. Denied or retracted responses
do not include a descriptor, name binding, hash or size.

A private no-store response begins with a big-endian 32-bit byte length
and a bounded UTF-8 JSON envelope. Request rows retain resolution evidence,
descriptor ID, content hash, size, chunk count, status and a payload slot.
A null slot means a cache hint omitted the bytes. The shared #32487
manifest in `graph/bundle-manifest.mjs` indexes distinct transferred
payloads by their first eligible descriptor in stable priority order.
Offsets apply to the concatenated raw payloads, excluding transport
framing. This transport uses only raw entries.

Each payload consists of length-prefixed fragments bounded by the scalar
answer limit. Zero terminates a successful payload. The next four values
above the limit indicate not-held, authoritative-missing,
denied-by-classification and retracted respectively. This lets a source
fail after sending a prefix without aborting later objects. Invalid
framing, policy mismatches and aggregate budget violations abort the
transport. Cancellation propagates to pending host reads.

## Verification and replay

Cache membership and byte storage use the payload hash, never the
descriptor ID. The client verifies local bytes and requests all missing
or corrupt omissions in one follow-up with the exact original descriptor
IDs, same policy and no summary. Aliases share bytes but retain separate
authorization checks, descriptors and journal entries. For chunked data,
the server can read through #32484, and the receiver reconstructs the
#32483 commitment before installing bytes. The client retains distinct
verified payloads up to its configured aggregate limit. Boot waits for
all its own rows to succeed. Callbacks get private copies and may run
before lower-priority payloads are read.

The trusted journal is in original request order. It excludes payloads,
priorities, slot numbers, summary and transport details. `recordGraphGet`
projects a scalar answer and its trusted host resolution onto this same
record. Replay verifies the local bytes under the same policy and issues
no sends or name resolutions. `graphGetValue` delivers a scalar answer
with the pinned binding using the existing player encoder. Large items
stay with the host and never expand the scalar event limit.
