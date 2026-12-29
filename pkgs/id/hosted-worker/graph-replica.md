# Hosted graph replica

The trusted Node replica can create a connector with
`hostedGraphReplica({ origin, editorOrigin, issue })` from
`scripts/graph-replica.mjs`. The host pins an HTTPS service origin and
an exact HTTPS or HTTP loopback editor origin. Only a private host
with its own trust store should supply a custom TLS CA.

On each connection, `issue(signal)` returns the authenticated caller's
`bearer`, one-use `pair`, approved `target` (doc, host, session, head),
optional `presence`, membership abort `signal` and synchronous
`current()` predicate. The authority must check the account, document
and membership before issuing a pair. Abort the membership signal on
revocation. The issuer must honor cancellation.

Call the connector with a native AbortSignal tied to the editor session.
Pass only its returned value through the local bridge to
`replicaTransport`. This contains the two loopback socket addresses and
target selection. Keep the issuer, upstream addresses, credentials and
trust settings outside the browser. The editor verifies the returned
session identity before applying content.

Each channel has a fixed path. Redirects are refused. Both local
connections must arrive within 30 seconds. Losing a channel, exceeding
the frame or buffer budget, or ending the session closes the pair.
Reconnecting needs a new grant. No generic HTTP proxy is installed.

Run `node --test smoke/graph-binding.test.mjs` after installing package
dependencies on Fleet. The test gateway uses a temporary local TLS
certificate and a private workerd registry. It does not provision live
callers, configure a service binding or enable hosted graph sessions.
