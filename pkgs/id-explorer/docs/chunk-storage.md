# Metered chunked files

The private account host can bind a file transport to its current
authenticated request. Keep the handle on the server. Resolve the namespace
and object through the authorized publication first. Use the existing
[chunk format](chunk-object-model.md). The flat adapter still rejects a
chunk manifest and packs over 16 MiB.

```js
const files = await service.bind(request);
await files.storeChunks(namespace, object, descriptor, request.body);
```

Supply the canonical file descriptor and its exact graph ID. The service
reserves the declared logical size against the current publisher and group
policy before pulling a body. It checks each part against the remaining
size, derives canonical boundaries and rereads SQLite through the normal
chunk verifier. Only a matching final descriptor is committed. A competing
write cannot use the same reservation. An existing object must be dropped
before replacement. The private adapter defaults to 64 MiB per stream.
The host can set `maxChunkBytes` independently of the signed allowance.

A reservation uses one rate slot. Completion checks the current byte
limits again. Reports show committed bytes. Admission includes in-flight
reservations. A failed or aborted upload releases its staging rows.
An interrupted process leaves a reservation for up to fifteen minutes
before it becomes eligible for cleanup. Opening the host and beginning
a flat or chunked upload each reclaim up to four expired generations. Call
`service.pruneUploads()` from the owning actor's maintenance pass to
continue cleanup when there are no writes. It returns the count removed.
Reserved capacity remains held until cleanup.

```js
for await (const part of files.readChunks(namespace, object, start, end)) {
  await transport.write(part);
}
```

The start offset is inclusive and the end is exclusive. Omit both for
the entire file. Each yielded array owns only its requested bytes.
Close the iterator on disconnect. Bind cancellation to the original
request. The ledger reserves the range and reconciles the verified
payload delivered to the transport, including on cancellation or
revocation. HTTP framing and remote acknowledgment are outside this
measurement. No bundle choice is inferred from these reads.

Pin and replica requests use the existing `request` method. The ordinary
`drop` method removes only that generation and debits its original
publisher. A stale reader cannot resume on a new generation. Telemetry
loss cannot change the namespace limit or the account debit.

This adapter adds no public file route. Exercise the private host on
Fleet from `pkgs/id-explorer` with the normal Chromium and Node setup.

```sh
node --experimental-transform-types --test test/*storage*.test.mjs test/graph-chunks.test.mjs
node --experimental-transform-types test/storage-view-browser.mjs
```

## Serving an authorized publication

To connect the private storage service to HTTP, supply
`resolveFile(actorId, publicationId, action)` when constructing
`privateStorage` and forward the four exact POST routes below to
`service.fetch(request)`. Keep the default off until the resolver can
verify a visible publication, check its closure and admit the transfer.
It must return a trusted `{ namespace, object, file, current }` for that
actor and action. The synchronous `current()` must return true only
while that exact decision is valid. A missing resolver disables all four
routes. Existing catalog, session and allowance checks still apply.

Pass the graph ID in `x-id-publication` on a same-origin POST with the
authenticated account cookie. Do not send an owner or descriptor.

- `/private/storage/file/store` accepts the exact bytes as
  `application/octet-stream`. The descriptor selects flat or chunked storage.
- `/private/storage/file/serve` takes no body and returns a private,
  uncached binary attachment. Chunk reads start on demand. Consume to
  completion and verify the graph identity before accepting the response.
  A stream error invalidates the result even if the HTTP headers arrived.
- `/private/storage/file/pin` and `/private/storage/file/replica` take no
  body and meter accepted requests. They do not assert replication.

Successful writes and requests return 204. There is no removal route,
byte range selection, public upload or default host grant. Use the
bound server API above for partial reads.

### Promoted built-in builds

Use the publication index to prepare a resolver for a verified first-party
release. Keep the account and publication catalog in its own transaction
domain. Use separate storage for the metered files and counters because
the live release check opens a catalog transaction during admission.

```js
const resolveFile = await index.storageResolver(release, publicationHost, allow);
const files = privateStorage(fileStorage, { ...settings, resolveFile });
```

The synchronous host policy `allow({ actor, action, namespace, binding, object })`
must return true for this operation. Send the promoted **binding** as
`x-id-publication`. Neither a manifest nor a file ID selects the program.
The resolver verifies the closure before use and keeps only the build
descriptor for storage. It checks permission, closure validity and the
current promotion during transfer. Prepare a fresh resolver on promotion.
Retained historical releases keep their existing replay path. The host
still owns the release connection and disconnects it on retirement.

### Metering release dependencies

The private release host may opt exact retained files into the same
allowance as the executable. Supply a separately reviewed list of graph
IDs and check the specific object and action in the host policy.

```js
const resolveFile = await index.storageResolver(release, publicationHost, allow, {
  dependencies: [approvedArtId, approvedDemoId],
});
```

The host reopens each descriptor from this promotion's verified closure.
For a dependency send its exact ID in `x-id-dependency` alongside the
binding in `x-id-publication`. Omit the dependency header to address
the executable. The default list is empty. A shared file's presence in
a different release grants no access. A new promotion retires the whole
resolver, including any in-progress dependency grants.

Storing the same file twice in one namespace consumes two upload starts
and one file's worth of storage. Pin, replica and delivery operations use
the same account limits across the build and all approved dependencies.
A storage operation never promotes a release or replaces its archive.

### Anonymous delivery of an approved public file

Before enabling anonymous reads, the private operator supplies two
independent decisions. `resolvePublished(binding, object)` returns a
current grant for the exact binding, descriptor, object and namespace.
`authorizePublic(scope)` must synchronously approve the public projection
of that object for the current owner and era, including takedown status.
It receives a null user and the action `serve`. Never substitute a
publisher's session or infer public consent from a file ID.

```js
const lookup = await index.storageResolver(release, publicationHost, allow, {
  dependencies: [approvedArtId],
});
const files = privateStorage(fileStorage, {
  ...settings,
  resolvePublished(binding, object) {
    return lookup(null, binding, "serve", object === release.artifact ? null : object);
  },
  authorizePublic,
});
```

If separately mounted, `files.fetchPublished(request)` handles only
`GET /published/{binding}/{object}` on the configured origin. Both IDs
include their literal `content/` prefix. Send with credentials omitted.
The ordinary private handler does not expose this method. No Worker
route is installed. Cookies, authorization headers, query strings and
ranges are refused. An unavailable, unapproved or over-budget file gives
the same empty 404 before delivery. A failed stream invalidates the read.

The namespace, stored copy and current classification must all be public.
The reader pins the exact generation through the last pull. Signed rate
and egress limits, including active reservations, are shared with the
publisher's authenticated operations. Headers reserve the whole payload, including before the first pull.
Anonymous delivery charges the bytes handed to the HTTP stream once,
without an intermediate bundle transfer. Aborting a transfer reconciles
the delivered bytes. Responses are uncached attachments. Verify their
graph IDs before use. Retrieval grants no execution or mutation rights.
