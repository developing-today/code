# Private peer takedown notices

A server's public decision can inform another operator. Each server
makes its own decisions. The optional private transport requires
explicit operator delivery. No route is enabled by default.

## Home catalog

An operator calls `intake.peerNotice(request, provenance)` with the
opaque receipt ID of an existing public decision. The issuer signs
only the redacted scope, action, rationale class and status, along
with the case, timestamp and provenance IDs. Name and binding hashes
are qualified by the public namespace ID. Bare object hashes are not.
No reporter or target username, spelling, raw reason, personal contact,
filing, actor signature or evidence is included.

The source checks its operator permission, local home, current case
classification and public target again after the signature. Filings,
privacy actions, findings and private decisions cannot be exported.

## Receiving catalog

The host supplies `takedownPeer(home)` from independently verified
server identities. Passing this check only authorizes a notice to be
retained. It cannot authorize a local suspension or other action.
Pass the issued envelope to `intake.receivePeerNotice(envelope)`.
The recipient verifies the pinned home and the entire bounded notice,
checks the pin again, and records at most one row per home and source
decision. A server cannot import its own notices.

Set `peerNotices: true` in the private admin host and route the
`peerNotices` read to `intake.peerNotices(request, page)`. Only current
operators can review notices. Revoking recognition hides the source.
The list shows historical statements at issue time, including reversals.
It does not assert that an old notice still applies. To act locally, the
operator needs a separate local report, evidence and signed decision.

## Private delivery and confirmation

The trusted ID or PM host can offer explicit delivery by supplying
`host.deliveryPeers` as an array of `{ home, label }` rows. Each eligible
decision in the public log preview can be sent to a selected home.
Route `deliverPeerNotice` to `intake.deliverPeerNotice(request, input)`.
Only `home` and `provenance` come from the panel. An authenticated direct
operator session and a current grant in the catalog are required.

1. At the sender, configure `peerChannel(home, actor)` to return a fixed
   HTTPS origin, a synchronous `current()` guard and an authenticated
   `dispatch(request)`. The host must honor cancellation, the 15-second
   deadline and the no-follow redirect policy. Keep credentials private
   to that transport. Use HTTPS with authenticated peers. Never forward
   account requests, cookies or browser authorization.
2. At the recipient, bind only the private POST path
   `/private/takedowns/notices` to `intake.receivePeerDelivery(request)`.
   Supply `peerSession(request)` that authenticates the sending server
   independently and returns its `home` and a synchronous `current()`.
   Both hosts also check their independent `takedownPeer` projections.
3. The receiver rechecks session and recognition when committing the
   notice. Its home signs a private receipt tied to its identity, the
   notice ID and a fresh nonce. The client verifies this receipt before
   displaying confirmation. A lost reply leaves delivery uncertain.
   Retry the same decision to get a fresh receipt for the same notice.
   A receipt confirms retention only. The receiving operator still needs
   a separate local decision to take any action.

The isolated tests use two independent SQLite workerd catalogs, a
loopback HTTPS listener with a development certificate and an ephemeral
test channel. The browser exercise sends from PM and inspects the notice
in mobile ID. No live provider or external server participates.
Run these checks with the private Explorer dependencies in Fleet.

```sh
node --experimental-transform-types --test test/takedown-peers.test.mjs test/takedown-delivery.test.mjs test/account-review-browser.mjs
```
