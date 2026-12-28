# Private peer takedown notices

A server's public decision can inform another operator. Each server
makes its own decisions. This opt-in adapter has no public route,
network client, replication or automatic enforcement.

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

The isolated test transfers envelopes between two independent SQLite
workerd catalogs in memory. No service address or live identity is used.
Run the following with the private Explorer test dependencies in Fleet.

```sh
node --experimental-transform-types --test test/takedown-peers.test.mjs test/account-review-browser.mjs
```
