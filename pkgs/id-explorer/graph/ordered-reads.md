# Ordered reads in a trusted host

Use `orderedReads` for scalar graph requests up to the existing 44 KiB answer limit. Keep the streaming and batch paths for larger objects. The result is a host record. Only its approved graph value enters a guest. Store the evidence in the session journal, and keep custody receipts distinct from visibility and permission.

## Configure a reader

1. Supply a short node ID, a scope for the current account, server and eligibility epoch, and the current classification policy ID. Never reuse a scope after revocation. Supply a private backing store for private data. The shared browser object store is for anonymous public data only.
2. Use a backing store with asynchronous `get(key)` and `set(key, value)` that preserves typed arrays and structured records. Use `orderedCache(cache, scope, policy)` when importing eligible pack records. Write bytes by content hash and the file wrapper by descriptor. The reader rechecks the bytes on access. Keep pinning, quota and removal decisions in the storage adapter. A failed write allows the current verified response but provides no offline guarantee.
3. Supply synchronous `current(scope)`, `authorize(row)`, `authority(args)` and `canForward(id, args)` decisions. They cover the active identity, allowed inputs and outputs, the authoritative endpoint, and visibility at the destination. The asynchronous `verify(row, peerId, { cached, signal })` must independently check owner evidence, currency of the binding or negative, and continued eligibility of a cached record. A matching peer ID alone is insufficient. Keep the eligibility epoch current even if durable invalidation fails.
4. Configure an ordered array of trusted upstreams or leave it empty to stay local. Use the hosted origin first where configured. The host selects endpoints. Each transport implements `send(batch, signal, path)` and returns a binary response from `serveBatch`. `orderedHttp` posts JSON containing the batch and bounded path to an explicit HTTPS or loopback endpoint. It omits browser credentials and refuses redirection. The receiving host must independently validate the request, check export eligibility, and preserve the visited nodes and remaining allowance on any recursive read. Enable forwarding only for a peer trusted with the remaining allowance. No public route is registered here.

A peer miss continues the search. Verified authoritative absence, retraction or refusal stops it. A missing connection is unavailable. A cached name is eligible only if the host explicitly allows stale names and verifies the record again. Its value says `kept` while the journal retains the original binding. A transport failure cannot turn another peer's missing record into authoritative absence.

## Exercise the adapter

Run `node --test test/ordered-reads.test.mjs test/ordered-read-matrix.mjs` from `pkgs/id-explorer` in Fleet with the project dependencies and Chromium installed. The same eight phases run in memory, across IndexedDB page loads and across SQLite Durable Object requests in workerd. A separate loopback HTTP test drops the peer, reads retained data, reports a missing object and reconnects to the original endpoint. All identities and endpoint decisions in these fixtures are synthetic. These tests do not establish native or Android parity or a live hosted deployment.

## Reuse a verified boot

Pass a handle from `retainedMedia(delivery, rows)` as `held`. Select only intended scalar media descriptors from the verified plan and use its original boot reader as the delivery. Both object IDs and content hashes remain subject to the reader's account, classification, policy and live release checks. A failed check on a retained member stops the lookup before contacting peers. No second persistent copy is created.

Other verified immutable peer answers use a per-reader memory cache of at most 128 scalar answers. Memory hits still require current classification. Drop the reader on sign-out and on policy or eligibility changes. Mutable names never use this fast path.

## Native public cache

Build the host helper with `cargo build --locked -p id-store --bin id-ordered-cache`
from `pkgs/id`. In a trusted Node host, open `nativePublicCache` from
`graph/native-ordered-cache.mjs` with the absolute executable and redb
file paths, a `bytes` budget and the reader's `scope`. Use a private
per-host directory. Pass this adapter as `cache` to `orderedReads`
with the same scope and the literal policy `public`. No guest selects a
path, executable, remote or scope. Use a different store for private data.

A single process serializes updates. The logical budget counts UTF-8 keys
and encoded value bytes, separate from redb file overhead. The cache holds
up to 2,048 rows of at most 128 KiB per value. An ordinary write replaces
or evicts the oldest unkept rows. A quota refusal rolls back all evictions.
A live verified response can still succeed even when its cache write fails.

For an explicit keep, pass `cache.keep([object, hash])` the exact descriptor
and content IDs of each selected file. The host rechecks the selection
and commits the keep together or refuses the request. Do not pass names,
mutable journal keys or a partial file. The limit is 256 IDs per operation.
Use `cache.remove(id)` only for explicit removal of that exact row.
A shared hash can serve multiple descriptors. Close the handle and drop
the reader when changing accounts, eligibility or retained sets. The
native filesystem is local, so remote withdrawal still needs contact.

Set `ID_ORDERED_CACHE` to the built executable and run
`node --test test/ordered-native-matrix.mjs test/ordered-reads.test.mjs`
in Fleet from `pkgs/id-explorer`. Each phase of the same shared probe
opens a new process on the same database.

## Direct private Worker requests

Use `orderedPeer` in `src/ordered-peer.mjs` on a dedicated, authenticated
HTTPS service binding selected by the host. No public route is installed.
The handler accepts a single ordered scalar request. It rejects browser
sessions and requires the actual sender among the visited nodes.

Supply the service's own `node`, `policy` and these trusted callbacks.

- `session(request, signal)` authenticates the transport and returns
  the immediate peer's node and a synchronous `current()` check.
- `authorize(reader, row)` checks export before lookup and during delivery.
- `resolve(reader, args, route, signal)` supplies the batch resolver's
  verified local result. For recursive reads pass the route unchanged to
  the local ordered reader with the same node ID. Forwarding defaults to
  zero hops. A higher server allowance can only reduce the received limit.
- `source(reader, row, signal)` provides only the selected object's bytes.
  Both storage callbacks must honor cancellation and current eligibility.

The client rejects all redirects. A failed transport never supplies an
authoritative negative. The workerd matrix exercises joined requests,
hop limits, withdrawal and refusal across two independent Workers.

## Browser, Android and Worker public storage

Use `publicOrderedCache({ store, scope, bytes })` with `browserObjects()`
or a dedicated SQLite Durable Object storage handle. Keep all writers for
a partition on this adapter. The scope, current identity check and byte
allowance belong to the host. The offline Android player uses the existing
pack limit as its default allocation for anonymous scalar reads. The
adapter has no authority over private packs, installation or execution.

For a named `graph.get`, the anonymous browser player reports `not_found`
only when its HTTPS same-origin resolver confirms absence. This removes
the old binding without caching a negative. An offline lookup with no
usable copy, exhausted peer misses or missing target bytes yields
`unavailable`. An exact hash request keeps its own `not_found` result for
missing bytes. Replay delivers the original recorded answer in either case.

The browser scalar reader snapshots up to 16 host-configured peers.
Each joined lookup gets four seconds across peers by default. Resolving
a name and fetching its target are separate lookups so a direct hash
caller can join the same download. One peer has 1.2 seconds for the
blob plus its descriptor, including streamed bodies. Hosts can set
`timeoutMs` and `hopMs` on `createGraphReader` from 1 to 30,000 ms.
A timeout aborts the fetch, allows the next peer within the remaining
budget and cannot confirm absence or replace a binding after the fact.

The public cache shares the native key and value limits, FIFO eviction,
explicit keep and exact remove. The byte allowance counts UTF-8 keys and
tagged payloads. It excludes the index and database overhead. Browser
upgrades account for prior rows in the same public partition on the
first mutation. A rejected keep, failed storage write or quota conflict
leaves prior data and its index together. Close readers after removal.
An origin cleared by its user or operating system still needs recovery.

The shared probe now imports an actual pack, keeps its descriptor and
content, reduces the budget after reopening, checks a refused write,
evicts ordinary bytes and proves explicit removal survives reopening.
Run the Android proof with the same disposable unsigned app as before.
The JVM and Chromium checks exercise packaged assets and player behavior.
Physical Android storage pressure requires a separate device check.
