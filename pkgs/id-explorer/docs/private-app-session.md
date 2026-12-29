# Private app identity and operations

Use `admitPublisherApp(query, host)` from `src/payments/private-app-session.mjs` in the
trusted publisher process for a verified named release. Keep its return
value and the result of `serve` outside any guest, browser message or URL.
No public route or production service is enabled here.

## Admission and custody

Pass the authenticated publisher `request` and the live `PublisherAccounts`
as `accounts`. Supply the signed publication resolver as `publication` and
the namespace, world, registry, custody and signing policy as `admission`.
An optional synchronous `admission.currentPublisher(publisher, listing)`
can narrow the permitted publisher further. The actor must match the
signed admission and a directly owner-signed publication in the account
authority's namespace journal. The live owner, era, public key and path
must match. A third-party alias or a delegated publication cannot create
an app signing identity on the owner's behalf. This private path accepts
reviewed, first-party and service-compiled releases.
The publisher's namespace signer authorizes the app's
binding after verification of the release. Session, namespace and app
publication are rechecked before the binding write.

Hosted admission creates a wrapped key via `AppCustody`. Keep the wrapping
key and authorization callbacks inside the custody service. Its signature
log records attempts and outcomes. For self-hosting pass only the public
`selfHostedKey` and a trusted external signing adapter. Proof of possession
is required on registration and rotation. Recover the signed provenance
through `admission.registry.provenance(app.binding)`.

Rotate with `await app.rotate()` for hosted custody or
`await app.rotate(nextPublicKey)` for self-hosted custody. Reopen the
release on the new binding. App grants refer to the stable graph ID
`app.app`. To revoke or appeal an operator suspension, call
`await app.control("revoke" | "appeal", expectedHeadId, reasonCode)`
on the publisher host. The publisher session must still be authenticated.
If that session ended or the host restarted, a newly authenticated
publisher can call `controlPublisherApp({ listing, action, previous, rationale },
{ request, accounts, admission })` without reopening a suspended release.
Operator suspension, denial and reinstatement use the separate operator
signer and the same append-only registry.

## Reader and action boundary

Supply `readers` with storage, home, authority, pins, archive, policy and
any remote withdrawal signal required by the private release service.
Use a new dedicated port for each `app.serve(port, readerRequest, signal)`.
The peer opens the named release with `openConnectedRelease`. The viewer's
session is independent of the publisher's session. No privileged service
is exposed to that peer.

The trusted service supports the following operations.

- `await service.currency()` and `service.currencyEffects()` use the
  existing currency host and its reader-selected wallet, grants, exact
  app binding and live ledger rules.
- `await service.act(purpose, resource)` accepts `record`, `attest`, `ops`
  and `secrets`. The resource must identify an exact graph object.
  Supply a reference to the decision for a secret, never secret material.
  The two latter purposes require a fresh single-use identity challenge.
- Provide a synchronous `actions.allow(action)` for this app, release,
  reader, purpose and resource. It must return true before signing and
  after reauthentication. `actions.commit(id, receipt)` must synchronously
  accept and record the authorized handoff and return true. Keep the
  receipt private. Only its graph ID comes back from `act`. The embedding
  service remains responsible for storage, deduplication and any separate
  secret-delivery policy. A receipt never authorizes another action.

Use `verifyAppAction(registry, acceptedId, receipt)` from
`src/payments/app-actions.mjs` with the ID independently saved at acceptance
for historical evidence. It checks the signed action or challenge against
the binding at the time of the act. Current authorization always goes
through the live session, current registry and host policy. Local binding
watchers invalidate all handles sharing the same storage lane. A remote
subscriber must also supply a server withdrawal signal.
