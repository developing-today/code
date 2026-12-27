# Private reconnect drain

The host can queue one bounded page of work from #32443 using
`queueReconnect(host, { outgoing, incoming })` and resume the same job with
`drainReconnect(host)`. The module has no public route, guest capability or
background scheduler. The host selects eligible private work, applies the
sync opt-out, and retains its job IDs across restart.

## Durability and authority

Use a separate durable object store for each account and classification on
each side. Pass its Map-like `get` and `set` methods as `store`. A completed
write must survive restart. Use `reconnectCheckpoints(sql)` over private
SQLite storage to persist the intent, acknowledged heads, completed inbound
count and any quarantine. The key combines owner, policy and immutable job ID.
A fresh job is required for new work. A conditional revision update prevents
a late drain from rolling back a newer checkpoint.

Both hosts authenticate their own scope independently. Each supplies
`account()`, an optional abort signal, a discrepancy reporter and
`authorize({ owner, policy, job, direction, object }, signal)`. Grant only on
an explicit true decision. Check sync eligibility for the job on
`checkpoint` and current object permissions for `upload` and `download`.
Abort the session on sign-out, account change, opt-out or revocation. Bind
transports to that same authenticated session. Never accept a caller-selected
store, endpoint or identity.

## Transfer and recovery

1. Stage each upload with `storeChunkedObject` over `partialStore(store)`.
   Queue its immutable `{ object, file, base }`, using the returned ID as
   `object` and the expected previous head or null as `base`. Keep staged
   bytes through acknowledgement. A job permits 32 objects total and at
   most 64 MiB per object. Lower the limit with `maxObjectBytes`.
2. Bind `upload(request, pull, signal)` to `receiveUpload` on the receiving
   host. The temporary pull function serves only that exact object. The
   receiver uses the same manifest diff as downloads. Verified chunks are
   durable before the next chunk begins. A partial chunk can be requested
   again. Only a verified assembly reaches `commit(command, signal)`.
3. Commit atomically against the supplied base. Deduplicate retries by
   operation ID or by the progress service's exact base and payload rule.
   Include the transport success flag in `{ ok, head, history }`. A conflict
   exposes the current revision but cannot acknowledge a pending write.
   The authenticated response must match the operation ID derived from the
   scope, position, pinned object and base. A dropped response leaves that
   operation pending.
4. Queue inbound graph IDs from the authoritative gap log. Bind `send` to
   `serveReconnectBatch` and `pull` to the authorized #32484 source. The
   server's `describe` returns a pinned CDC descriptor. One #32485 batch
   carries just the remaining canonical descriptors by hash in a temporary
   store. Each payload then uses the #32491 diff in the durable store. A
   completed descriptor advances the cursor only after whole verification.
5. On interruption, resume at the next eligible connection. A discrepancy
   persists a blocked job and the partial reader records the evidence. Keep
   the quarantine for explicit review. A completed job returns its heads and
   count without more transport calls.

The regression in `test/graph-reconnect.test.mjs` closes and reopens SQLite
after an interrupted upload, a lost progress acknowledgement and an interrupted
download. It compares the complete private stores, graph heads, progress history
and successful chunk ranges against a continuous drain. The fixture fixes the
creation time and revision UUID in the two independent progress databases.
