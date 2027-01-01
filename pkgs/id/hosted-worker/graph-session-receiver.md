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
must abort the corresponding signal even after handoff.

After an authoritative account, binding or tenant change, the trusted
host calls `await receiver.revalidate(bindingId)` for each affected
binding. Deliver that notification to each session actor holding it.
A single uncached read checks all its pending, half-open and connected
pairs against their own admitted keys, jurisdictions and live rosters.
A refusal retires both channels and consumes the pair. The return value
counts retired pairs. A failed read retires the affected pairs before
propagating the error. An old lookup cannot close a replacement issued
during the read. Ended pairs leave the index immediately.

The host owns change delivery. There is no polling, public notification
endpoint or automatic D1 trigger here. To withdraw access immediately,
abort the membership signal before doing asynchronous registry work.
Reactivation always requires a fresh grant.

Run `node --experimental-transform-types --test test/graph-session-*.test.ts`
and `node --test smoke/graph-binding.test.mjs` with the Worker dependencies
on Fleet. The private workerd fixture uses a real migrated D1 database
and a separate service binding. It changes the active key between
upgrades, retires half-open and connected sockets and exercises rejoin.
Live activation still requires the provisioned host, authenticated caller
directory, authoritative roster and independent service binding. These
tests add no production caller or public grant endpoint.

## Two-machine private Worker exercise

Use two Linux Fleet runners with separate boots and the same revision.
Each needs the built ID web app, the `collab_graph_authority` example,
Chromium, the ID Explorer and hosted Worker dependencies, Node and
OpenSSL. From `pkgs/id`, set `ID_GRAPH_AUTHORITY` to the absolute path
of that binary and `CHROME_BIN` to Chromium. Set `ROLE` to `host` on
one and `guest` on the other.

```sh
export ID_GRAPH_HOSTED=1
export ID_GRAPH_NODE_DIR="$(mktemp -d)/identity-state"
node web/scripts/collab-graph-nodes.mjs prepare "$ROLE"
```

Exchange only the printed public introductions over a trusted channel.
On each machine set `PEER_INTRO` to the other machine’s introduction
without the `INTRO ` prefix. Start both runners within 90 seconds.

```sh
node web/scripts/collab-graph-nodes.mjs run "$ROLE" "$PEER_INTRO"
```

Each browser uses its own local TLS gateway, private front door,
migrated registry, service binding and native replica. Registry keys
match the two editor identities. Only the operator relay connects
machines. The guest loses both live sockets when its account is
suspended and rechecked. After reactivation it requests a fresh pair,
catches up on exactly `[1,3)` and submits its offline edit. Check for
two Worker upgrades on the host, four on the guest, matching version 4
heads and successful redb replay on both. This exercises private
workerd instances. It does not contact a deployed Cloudflare session.

## Plaza, Web Wasm, and Stdio ABI Cross-References

Hosted worker graph-session actors replicate session state alongside world hosts that execute guest modules under the pinned Roc platform ABI contracts:

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols implemented across [`examples/roc-world/host/src/host.zig`](../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports implemented across [`examples/roc-web-wasm/host/src/host.zig`](../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`).

## Capability, Schedule, and Exchange Cross-References

- **Capabilities & wants protocol (`id-caps`):** [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) specifies the capability and want negotiation contract paired with hosted graph sessions.
- **CI schedule coverage:** [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`, `5–60 min` per-job timeouts) executes the `pkgs/id` verification matrix, tracked in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md).
- **Patch-series exchange contract:** [`doc/living/patch-series-exchange.md`](../../../doc/living/patch-series-exchange.md) governs producer/consumer delivery for living specification updates.
