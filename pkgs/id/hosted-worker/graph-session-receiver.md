# Hosting multiple graph sessions

The trusted session host creates a `GraphSessionReceiver` from
`src/graph-session-service.ts` with the graph service's issuer, audience
and dedicated signing key. Keep the receiver in the same stateful host as
the session authorities. Both upgrades for each issued pair must reach it.

After resolving the signed host and admitting a session, the host creates
one local issuer with `receiver.authority({ signal, current })`. Keep this
issuer private to that session. For each authorized member, pass the
existing `GraphSocketGrant` to `issuer.issue(grant)`. Only the trusted
replica needs the returned one-use pair. The grant owns the pinned socket
target and the membership check. Neither comes from request parameters.

Expose only `receiver.fetch(request)` to the front door's private service
binding. The pair selects its issuing authority. That authority checks
the signed caller and the session and member decisions on each upgrade.
Pending routes share the existing 1,024-pair limit and expire after 30
seconds. Completion removes the route. Aborting the session or member
signal also retires active streams through the signal passed to `open`.

The private fixture in `test/graph-session-receiver.test.ts` exercises
interleaved upgrades for one caller on two independent authorities.
It uses local socket doubles. Deployment still requires a host, verified
live tenancy, a caller directory and an independently configured service
binding. This module adds no public provisioning endpoint.
