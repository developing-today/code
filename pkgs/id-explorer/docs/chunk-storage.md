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
