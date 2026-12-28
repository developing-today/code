# Private hosted graph session verification

[#34301](https://github.com/developing-today/code/issues/34301) needs evidence
for both WebSocket upgrades across an actual Worker service binding. The
existing [admission design](../2026-12-27T21-29-00Z_feature_hosted_graph_editor/2026-12-27T21-29-00Z_feature_hosted_graph_editor.md)
also requires a fresh tenancy decision on each half. The in-process acceptance
test exercises the application and native authority with a fixed active
registry response.

Use isolated Miniflare workers for the deployed front-door entry point and
a private session receiver. Migrate an empty local D1 database from the
tenancy schema. Give two ephemeral callers independent accounts and bindings.
Give the graph service its own issuer, audience and signing key. Configure
no public route to the receiver or the fixture controller.

The receiver uses the existing GraphSessionService. The trusted test host
issues one short-lived pair per admitted member. It owns the connection
target and current roster generation, and explicitly aborts grants on
withdrawal. A browser only receives single-use loopback endpoints. Keep
credentials, context headers, pair IDs, document bytes and local endpoints
out of diagnostics.

**Verified when** both channels upgrade via the real front door and
binding, and binary data and control messages reach the expected host.
Observe a D1 state change between upgrades, a stale roster, withdrawal
before and after pairing, and independent access for the other member.
Require the existing unconfigured refusal. On the browser path, check
two editors, catch-up after disconnection and the reopened native log.

This is private integration evidence for
[#32507](https://github.com/developing-today/code/issues/32507).
Deployment and live provisioning require independent verification.
