# Cache summaries for batch reads

The [cache summary module](../graph/cache-summary.mjs) exchanges one binary
hint per authenticated upstream, session and classification tier. A hint
lives only for this negotiation. Keep it out of public graph objects, logs,
persistent storage and replay journals.

## Host responsibilities

Supply `scope` with opaque upstream and session identifiers and one tier of
`public`, `account` or `private`. Use fresh session identifiers when accounts
or grants change. Never put a credential in an identifier. Both hosts pin
their own scope from the authenticated connection.

- `entitled(scope)` checks the current identity, upstream entitlement and
  policy revision before and after building or accepting a hint.
- `classify(hash, scope)` returns the object's tier. Only exact matches
  enter this summary. Unknown and out-of-scope holdings are omitted.
- `resolveSet({ kind, id }, scope)` reads the verified membership of a
  release, reusable bundle or offline install from the host's own records.
  It returns canonical payload hashes. The kinds are `release`, `bundle`
  and `offline`. A declaration requires both hosts to resolve that set.

Pass verified local payload hashes as `held` and optional set IDs as `sets`
to `createCacheSummary`. A set is declared only when every member is present
and visible in this tier. Overlapping sets cover a member once. An incomplete
set falls back to summarizing the eligible objects individually.

Give the returned `Uint8Array` directly to `loadBatch` as `summary`. On the
server call `await cacheMembership(body.summary, authority)` only for an
initial request with a summary. Pass the resulting predicate as `held` to
`serveBatch`. The server first authorizes each item independently. Every
omission is provisional until the client verifies its local bytes against
the received manifest. The [batch transport](../graph/batch.mjs) joins
missing and corrupt items into one exact-ID follow-up without a summary.
Only verified bytes can reach boot. A rejected hint can be discarded and
negotiated again from the current, authorized inventory.

## Wire and cost

The complete binary envelope is capped at 16 KiB, or a smaller host
`maxBytes`. The first four bytes give the big-endian header length. Canonical
UTF-8 JSON follows with schema `id.cache-summary/v1`, scope, set declarations,
mode and remaining unique count. Each set carries its kind, ID and a
commitment to the JSON array of sorted unique member hashes. The server
recomputes the commitment. A 32-byte BLAKE3 checksum covers the length,
header and payload to detect corruption. The authenticated connection
supplies identity. Send the binary bytes directly to preserve this cost.

Up to 64 remaining hashes use an exact payload of sorted 32-byte digests.
Both sides must explicitly enable `fullSync` for longer exact lists, capped
at 256. Otherwise seven 32-bit words of each canonical BLAKE3 digest select
bits in a Bloom payload of `ceil(6 × count / 5)` bytes. Insertion and lookup
use the same positions. Oversized inputs fail before upload. There is no
truncation. The host accepts at most 12 declarations, 65,536 local entries
and 65,536 resolved set members in total.

The [summary tests](../test/graph-cache-summary.test.mjs) report the exact
upload size and measured false positives for a 10,000-object inventory.
The [paired tests](../test/graph-cache-negotiation.test.mjs) exercise the
actual filter, batch manifest, one repair request and a complete warm boot.
