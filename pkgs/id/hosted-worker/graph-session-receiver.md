# Hosting multiple graph sessions

A hosted session actor creates one `tenantGraphReceiver(config, database)`
from `src/graph-session-tenant.ts`. Bind its own handle to the authoritative
tenancy D1 database. Supply the graph service issuer, dedicated audience
and signing key. Keep the receiver in the same stateful host as the
session authorities. Both upgrades for each pair must reach it.

After resolving the signed host and admitting a session, the host creates
one local issuer with `receiver.authority({ signal, current })`. Keep this
issuer private to that session. For each authorized member, pass the
`TenantGraphGrant` to `issuer.issue(grant)`. Pin the binding, jurisdiction
and Iroh key from verified roster membership. A key change requires a
new admission. The grant owns the socket target and membership check.
Only the trusted replica needs the returned one-use pair.

Expose only `receiver.fetch(request)` through the private service binding.
The receiver verifies the signed caller and the pair before doing registry
I/O. Each channel reserves its slot, reads the account, binding and tenant
together without a cache, and rechecks them after opening. A blocked
account, changed key, inactive binding, missing tenant or jurisdiction
change denies admission. Registry failure aborts both halves and returns
an unavailable result. The local authority and roster must also remain
current across each await. The lower-level `GraphSessionReceiver` alone
has no registry binding.

Pending routes share a 1,024-pair limit and expire after 30 seconds.
Completion removes the route. In `open(channel, signal, retirePair)`,
close the stream when the signal aborts and call `retirePair()` on
disconnect or error. This closes the other half while keeping unrelated
pairs usable. On session end or membership withdrawal, the authority
must abort the corresponding signal even after handoff. The registry
reads cover admission only. They do not poll a connected session.

Run `node --experimental-transform-types --test test/graph-session-*.test.ts`
and `node --test smoke/graph-binding.test.mjs` with the Worker dependencies
on Fleet. The private workerd fixture uses a real migrated D1 database
and a separate service binding. It changes the active key between
upgrades, retires half-open and connected sockets and exercises rejoin.
Live activation still requires the provisioned host, authenticated caller
directory, authoritative roster and independent service binding. These
tests add no production caller or public grant endpoint.
