# Host launch decisions

This internal #32438 / #32570 path has no public activation. It covers the
importless Wasm profile's exact public graph reads and clock ticks.

Create one `createLaunchPolicy` per authenticated wallet and trusted origin.
The trusted host supplies its user identity, Ed25519 signing keys, a prompt
such as `launchDialog(surface)`, and a durable `append(receipt)` that returns
true on success. Give `policy.open(input, host)` the same signed input and
host controls as the isolated runner. The host grant set is the upper bound on
requests. The worker receives only the user's selection within that bound.

The policy verifies admission, publication, pins and bytes before showing a
prompt. The browser prompt requires a trusted top-level document. It dims and
disables the app surface, quotes bounded app text separately and closes on
withdrawal. Guest code starts only after the decision. An escape or denial
leaves app-self access only. A required but ungranted effect refuses the run
with `reason: "capability"` and the host can distinguish `grant: "no-grant"`.

A decision binds the signer to the exact admission digest, app and publisher,
declaration, host ceiling within it, selection, duration and preceding
decision. The signature covers the literal UTF-8 domain
`id.host.privilege/v1\n` followed by the exact record bytes. A change of
permissions, eligible subset or pinned libraries prompts again. A new build
with unchanged declarations can carry the prior narrowed selection. The
default validity and recent-use window share one setting of 30 days. Only a
successful run refreshes recency. An explicit open-ended grant still needs
review after inactivity. `policy.list()` returns copies of live standing
selections and session use counts. `policy.revoke(publisher, app)` withdraws
the selection and interrupts an active run or prompt before logging.

Standing state lasts only for this wallet session. A new session prompts
again. Signed receipts provide audit evidence and cannot authorize a guest
on their own. Durable Meadowcap graph grants, namespace and path conditions,
user ride-along rules, graph-backed usage accounting and the full grants view
remain dependencies of #32570. Additional requests get separate decisions by
default. A no-additional declaration blocks escalation under #32571.
