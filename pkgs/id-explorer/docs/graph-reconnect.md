# Private reconnect drain

The host can queue one bounded page of work from #32443 using
`queueReconnect(host, { outgoing, incoming })` and resume the same job with
`drainReconnect(host)`. The optional foreground and service worker
adapters below discover pending jobs across restart. The trusted host
selects eligible private work and supplies the user's sync preference.
No guest capability or public route is registered.

## Player runs

The hosted Player records disconnected frames and keeps the run in the
current profile's local replay cache. On connection, while visible and
during play, the authenticated uploader checks the existing sync setting
and the original archive permission. Only an explicitly public saved
permission intersected with the current policy permits public sharing.
Pool stays private. For supported solo score runs, the Player sends a
single local seat and omits the game's claimed result. The verifier checks
the complete disclosure grammar, replays the controls, computes the score
and binds a receipt to the authenticated owner. A retry compares the same
projected frames. Archives started with the old signed-in header resume
privately under their original identity and remain ineligible for a rank.
A device backup key alone cannot authorize an upload.
Standalone replay pages have no signed-in local archive scope.

Frame acceptance and score verification are separate. A matching prefix
allows a retry to send only missing frames. A missing verdict, temporary
issuer failure or delayed ranking keeps the check queued across reload.
Retry delays rise from 30 seconds to eight minutes. A permanent negative
verdict remains visible alongside the local replay without changing the
player's progress. A saved failed check from the old three-attempt limit
can resume. Pending checks count as unsent work during cache cleanup.
The bounded replay cache is still subject to device limits and eviction.

The Player measures replay logs, recovery drafts and pending checkpoints
for the active profile. **Clear Cache** removes that profile’s logs and
drafts, including large bodies referenced by its exact recovery slots.
It leaves checkpoint backups, other accounts, ambiguous legacy bodies
and unreferenced bodies alone. The original device ID uses local draft
slots and its own account for checkpoints. A profile switch retires the
open cache controls.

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

## Continuous foreground and worker recovery

Use [startReconnect](../graph/reconnect-client.mjs) in the authenticated
foreground host with the same transport, account, authorization, policy,
store and checkpoint adapters. Its optional second argument is the
foreground event target. Sync is on by default. Supply one live
`enabled()` predicate for the user's durable opt-out and call `wake()`
when that choice changes. Every checkpoint and object gate checks the
current account and preference. Abort the host signal immediately on
sign-out or access withdrawal. Close the controller before switching
accounts.

- `started` is the first drain. An empty queue needs no connection.
  `queue(job, intent)` verifies and persists eligible new work immediately
  and requests a wake. It finishes after local persistence. A remote
  acknowledgement requires a successful drain. Jobs queued while a pass
  completes trigger a trailing pass.
- Online, page show and resume events wake the foreground client.
  Offline events interrupt the active pass. A lost response leaves the
  checkpoint pending and schedules a retry after 500 ms, doubling to a
  maximum of 30 seconds. A new wake can retry sooner. Stop the controller
  with `close()` when leaving the account session.
- A host with a service worker may pass its registration's `sync`
  manager as `background`. Register `listenReconnect(self, resolve)`
  synchronously in that worker. For the opaque tag, resolve the current
  authenticated host or return null after sign-out. Only a matching
  active account and policy can drain. The worker calls `waitUntil`,
  asks the browser to retry interrupted work and releases any per-event
  adapter via `closeReconnect()`. A browser can decline or delay
  Background Sync. The next available client still discovers the work.
- An observer sees only state, completed count and blocked count.
  Withdrawn or quarantined jobs cannot hold unrelated eligible jobs
  behind them. A conflicting remote head surfaces as `unresolved`.
  Its original local payload and base remain pending. A damaged
  checkpoint or unavailable account key blocks recovery and does not
  trigger a tight network retry. No wake or transfer grants permission
  to publish a private record.

The SQLite adapter discovers pending jobs with a partial index over the
same checkpoint rows, including older queued work. Discovery is scoped to
an owner and policy and reads up to 16 jobs per page. The client keeps
paging until no more eligible work remains. The browser uses Web Locks
across windows and workers along with the same conditional checkpoint
transition.

[Browser storage](../graph/reconnect-browser.mjs) supplies both a private
graph staging store and checkpoints. The trusted host supplies a live
account guard, policy, signal and nonextractable 256-bit AES-GCM account
key independently to each authorized client. Never store that key in the
checkpoint database or pass it to a guest. Only encrypted payloads,
opaque scope and object keys, revision, order and pending metadata enter
IndexedDB. A job's pending index and encrypted state commit together.
An opt-out stops transfers without deleting user saves or queued work.

## Evidence

[Native lifecycle checks](../test/reconnect-client.test.mjs) cover
bounded discovery, a denied job, late enqueue, opt-out, account changes,
automatic retries and worker acknowledgement. The
[Chromium proof](../test/reconnect-browser.test.mjs) uses loopback HTTP,
real IndexedDB, Web Locks, a foreground online event and a registered
service worker. The test reports whether Chromium accepts Background Sync
registration. The default Fleet headless shell explicitly disables it.
The test uses Chromium's debugging protocol to deliver a controlled
SyncEvent after the foreground client closes. The server sees a single
logical edit after an intentionally lost acknowledgement and a worker
retry. A second edit survives registration refusal and drains on the next
foreground start. Set `CHROME_BIN` for the browser case. No public endpoint
or deployed service worker is changed.

## Private sync measurement

The trusted client may pass a `reconnectTrace` with the active run’s
`parent` and an authorized meter writer as `observe`. A fresh worker
uses a fresh context unless the host supplies a verified parent.
Checkpoints and protocol messages contain no trace material.

Each attempted object push or pull and each descriptor batch gets a
separate sync span. Push and pull count fragment requests at the local
adapter and actual returned payload bytes, including metadata. A failed
request does not count a reserved length as bytes transferred. The push
receipt and transport envelopes are outside this count. On a completed
pull, cache counters cover verified reused chunks and their bytes.
Batch counters come from the parser and include its framing. A failed
batch with no completed measurement leaves its counters absent.
A completed checkpoint has no further transfers to report. Meter loss
does not change the checkpoint or retry decision.
