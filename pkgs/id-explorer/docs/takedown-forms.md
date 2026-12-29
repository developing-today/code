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

A report can list up to 16 exact targets and 32 distinct evidence
records, including official claim and ownership references. Use the
narrowest scope for each target. On the official track, a single blank
target can be resolved from claim evidence. If adding targets, give
each one explicitly. The signed report keeps their order so an operator
can decide each item independently.

Review the category, reason, every scope, target and namespace, and
each typed evidence reference before signing. Cancelling keeps the
draft editable without signing it. A successful submission clears
the extra rows and all input values. Switching accounts discards the
form. The catalog repeats structural checks and verifies authorization,
evidence and the identity independently of this browser view.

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

## Public decision log

The isolated host mounts `intake.publicLogResponse(request)` at
`GET https://id.test/takedowns/log`. The method returns JSON with
`cases` and `after`. It needs no account session. Only a trusted host
with current public target records should bind this method. The public
Worker has no route to the isolated catalog.

Use `caseId` for one case and `limit` for 1 to 64 decisions per page
(default 32). Pass the last `after` value unchanged to continue, keeping
the same case filter. Stop on an empty page. A cursor that has become
private or belongs to another case returns the same empty page as an
unknown cursor. Start a fresh read to reconcile visibility changes.
Always honor `Cache-Control: no-store`.

A filing alone creates no public entry. The catalog groups decisions by
case, checks each target again on every read and omits withdrawn aliases.
A case-wide anonymization remains visible while any target adjudicated
before the action is still public. Anonymization removes usernames from
earlier entries without rewriting the signed decisions.
