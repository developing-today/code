# Private copyright intake

The isolated ID host exercises two paths on the test origin.

| Test URL                   | Submission                                  |
| -------------------------- | ------------------------------------------- |
| `https://id.test/takedown` | General, regular copyright or official DMCA |
| `https://id.test/dmca`     | Official DMCA only                          |

Both use the same official fieldset and submit to the same account catalog.
These paths are absent from the public Worker. The standalone markup keeps
the submit button disabled. A trusted top-level host mounts
`mountTakedownForm(root, path, host, signal)` and aborts the signal when the
account changes. The host supplies `principal()`, `resolveClaim(actor, claim)`,
`sign(event)` and `submit(path, packet, signal)`. Confirm the exact resolved
target with the user when signing. A signed packet carries the contact
commitment. The name and address travel separately in the private request.
Do not log request bodies or forward them to guest code.

The host binds claim evidence to the claimant, each target, claim record
and ownership record. It supplies the normalized identity, current claim
evidence and collision check consumed by `claimDecision`. The intake checks
these again after signing. An official submission requires real name,
address, ownership evidence, and either exact object hashes or claim
evidence. The ordinary filing requirements also apply. A regular copyright
report never silently becomes an official filing.

Only a copyright reviewer with operator authorization and a private
classification ceiling may retrieve the separated contact record. Each
successful read is audited. Neither reports nor the public projection
include those contact fields.

Email belongs to #32560. The [coexistence proposal](https://github.com/developing-today/code/pull/32705)
requires separate review. This fixture never connects to a mailbox,
provisions a recipient, changes delivery rules or accepts email as a claim.
