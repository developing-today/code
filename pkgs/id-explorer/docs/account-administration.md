# Private ID administration

The shared PM and ID Review panel offers **Administration** when the
trusted host enables the entry point. Both surfaces use the authenticated
account and the same catalog. Presentation never grants permissions.
Operators can return to the shared inbox without changing identity.

## Host bindings

Use `AccountAdministration(accounts, catalog, trust)` in the same account
Durable Object as the catalog and namespace authority. Pass the original
same-origin POST and a bounded, parsed command to `handle`. The owner
must match the direct active identity. The host supplies these bindings.

- `authorize(actor, area)` explicitly grants `catalog` or `resolution`
  independently. A PM service operator has neither permission by default.
- `release(actor, id)` returns the trusted kind and classification of an
  eligible publisher release. The manifest cannot make itself manageable.
- `key(actor)`, `ceiling(actor)` and `policies` bind account keys, current
  clearance and the allowed resolution contexts. Each context specifies
  its own pinned administrator key and classification.
- The web host supplies `administration`, `signPolicy` and an authenticated
  `administration` command adapter, alongside the existing review signer.
  The [shared account handler](account-takedown-host.md#share-administration-with-the-review-panel)
  can serve this command and the review inbox on both private origins.
  Abort the view on account, role or surface changes.

Featured and hide/show edits use `Catalog.write` and commit a signed audit
record in the same transaction. Each change commits to a particular
release, visibility, publication revision and preceding edit. A package
suspension remains independent of manual visibility. A stale screen must
refresh before editing. The panel excludes bundled releases.

The version editor signs explicit stable, pre-1.0, other-version and tie
rules. It preserves the other strategy settings and uses the verified
`OverridePolicies` head for that context. The initial strategy is the
signed-record ladder. The resolver continues to enforce all privilege
and eligibility checks.

## Storage

In either private account host, enable `host.storage` only when the
same-origin `/private/storage` handler uses the authenticated catalog.
The handler verifies the session, role and current operator. The panel
compares that identity with the active review account before opening a
report. The navigation flag never grants permission. Abort the host signal
when changing identities or leaving the account surface.

Publishers can read their own limits and select a group they publish for.
Open the group before reading one of its namespaces. Every request checks
current membership. **View account** returns to personal usage. Operators
can review differences before signing an override or restoring defaults.
A service restart requires opening a new view. Leaving storage closes the
view and cancels pending requests.

Run `node --experimental-transform-types test/storage-view-browser.mjs`
with the private Fleet Chromium setup. This uses two isolated device
accounts and signed allowances without changing a deployed policy.

## Verification

Run `node --experimental-transform-types --test test/account-administration.test.mjs`
and the Chromium command in [account-notifications.md](account-notifications.md).
The fixture uses synthetic device identities, its own SQLite catalog and
two private browser surfaces. It exercises real catalog projections and
namespace resolution before and after a signed policy change.

No public routes, live roles, PM infrastructure controls, payment approvals,
external messages or production services are enabled here.

## Private sign-in decisions

Network access and user sign-in are separate permissions. A trusted
host supplies the permitted subjects from `loginSubjects(actor)`. Each
row contains a display label, a kind of `ip` or `user` and a stable ID.
A network ID is an opaque reference to a verified address, never an
address copied from an input or a forwarded header. A user ID identifies
a current account. The administrator cannot block their own ID.

Only a directly signed-in administrator with private clearance and
`network` or `accounts` authority can see or change the corresponding
subjects. The panel requires a reason. IP blocks can expire or remain
until explicitly lifted. A user sign-in block requires an explicit
restoration. Both start off. Each signed decision names its predecessor.

The private host binds a source to a trusted connection and passes
`actor => administration.loginAllowed(source, actor)` as the fourth
argument to `PublisherAccounts.handle`. The source is checked at entry,
and source and verified account are checked again immediately before
granting a session. A missing or malformed source fails closed in this host.
The fixture uses two synthetic sources and the real ID sign-in flow.
The public Launchpad sign-in endpoint checks committed **user** decisions
in the same account catalog after authentication and before issuing a
web or paired Android session. A catalog with no administration journal
continues to accept ordinary sign-ins. The endpoint creates no tables or
administration grants and returns only the generic sign-in failure.
An explicit signed restoration permits a new sign-in immediately.

The public edge has a rotating rate-limit bucket. It cannot identify the
stable network subject required for an IP block. Only hosts with a trusted
source binding apply the separate network gate. The sign-in gates leave
existing sessions, account visibility and appeals unchanged.

## Connected execution

The private account host may supply a `runBudget(releaseId)` ceiling and
a separate `runtime` permission. Use the same long-lived administration
instance for edits and for `executionPolicy` on trusted `connectedRelease`
hosts. Bind the meter to the effective budget source returned by
`administration.executionPolicy.bind(app, hostBudget).budget`. The host
remains responsible for its admission key, grant checks and revocation
signal. Publisher metadata cannot choose those controls.

A runtime operator can disable connected execution independently of
catalog visibility, or narrow timeout, fuel, memory pages, output and
transfer quotas. The editor shows the administrator ceiling for each.
The connected host can always impose a tighter limit. Each signed edit
is scoped to a specific publisher release and requires the reviewed
publication revision and policy head. The policy stays with the app
across updates. A replaced build requires a fresh review before editing.

A committed change invalidates existing connected leases. Re-enabling
a release requires a new connection and the ordinary admission checks.
The policy leaves local copies and replays alone. The integration in
`test/connected-release.test.mjs` uses real worker execution and the run
meter to check completion, fuel refusal, timeout and revocation.

## Owner notices and counter review

The owner inbox lists delivered decisions with target, scope, rationale,
current effect and dispute status. A later decision keeps the earlier
notice visible as history. Owners can sign a counter, submit evidence,
request a temporary lift or file a single appeal with new evidence.

The separate operator queue requires a current operator and case
clearance. It includes the reporter, affected owner and authorized
review history. The initial review shows all four evidence tiers and
the assessed tier. An operator can screen the counter, extend the
evidence period, rule on a lift, then record the outcome when eligible.

Both surfaces submit signed actions against the current predecessor.
The existing dispute engine checks evidence, permissions and deadlines.
Filing, screening and requesting a lift leave the suspension in force.
Only an approved lift or a subsequent ruling changes that effect.
No notice leaves the account catalog.

## Profile visibility

A private account operator can hide or restore a user profile with a
separate signed reason. The host passes `id => administration.profileVisible(id)`
to the private `peopleResponse` adapter. A hidden profile projects as
an unset profile for other viewers and its profile activity is withheld.
The owner keeps their editor, and a viewer keeps their own nickname.
Sign-in decisions, original profile fields and graph history are unchanged.
This opt-in applies to profile lookup and profile activity only.

## Private review of requests to withhold amounts

Amounts stay public. This page records a decision on a single transfer
under #32553 and the M2 ruling in #32538. It has no activation path.

Only a directly authenticated administrator with the `recordings` role
and private clearance can see these requests. The trusted host supplies
`recordingRequests(actor)` for the actor's eligible transfers. It must
verify the authoritative transfer, unit and output digest and decide
which requests the actor may review. A trusted ledger host can derive
this projection with `recordingRequest(ledger, id)` from
[recording-review.mjs](../src/payments/recording-review.mjs). It checks
the settled output signature and original intent and excludes reversals,
batches and transfers already in the publication journal. The host
chooses the eligible requests. No production host enables this path.

For a private exercise, pass `reviewedVisibility` a trusted `review`
binding to `AccountAdministration.recordingApproval` and a separate
operator approval callback. The binding returns only a receipt ID,
after verifying the stored decision, signer, role, scope, namespace era
and current request. The operator signs just the transaction-specific
visibility record. Both the decision and the transfer are checked again
after signing. A changed authority signature invalidates the review even
if the output body is unchanged. Publication during approval also ends
the review. This proof is for private verification only. The public
journal and lookup do not consume it.

Each request contains exactly `kind` (`transfer`), `unit`, `operator`,
`tx_id`, `digest` and the requested `visibility` (`withheld`). The panel
shows the unit, transaction ID, unit operator and output digest. A signed
approval or rejection binds this scope, its request ID and the private
reason. The catalog checks the current request again at commit, records
a single immutable decision per unit and transaction, and rejects
conflicting or stale input. Neither party details nor output amounts
appear in the review projection.

The admin decision uses the namespace control signature. It cannot serve
as the separate operator signature in the [recording format](../src/payments/recording.md).
No review changes a ledger output, creates a redacted lookup, enables
the withheld format or alters the default visibility. The in-memory
ledger test checks the same signed outputs before and after a review.
The isolated browser test uses two registered-currency transfers, signs
opposite decisions in PM and ID, and verifies both public graph recordings
against the operator namespace after checkpoint publication.

## Operator notice outbox

PM and ID share a **Notice outbox**. It lists outstanding grants and
suspensions even after the original report has been marked read or a
new ruling has superseded it. The catalog checks operator authority,
case clearance and live fraud evidence before placing a notice on the
due or delayed list. Opening a card checks its ID and predecessor again.
The operator sees the reporter, affected owner, target, rationale and
any recorded delay reason. Only the affected owner or an authorized
representative receives the owner projection.

A current fraud decision with a verified ongoing finding permits one
signed delay. The operator chooses a local time within the verified
window and gives a private reason. Expiry, missing or replaced proof
and a superseding decision all return the notice to the due list on
refresh. They never send it. An operator can send immediately from
either list. Each signed send deposits a notice in the local account
inbox once, with no mail or external transport. Neither action changes
the enforcement decision or counter process.

Run `node --experimental-transform-types --test test/account-notice-outbox.test.mjs`
and the Chromium exercise in [account-notifications.md](account-notifications.md)
in the isolated Fleet checkout.

## Filer findings and the case log

A reviewer can record a finding against the filer from an opened
report. The selected item is cleared. The private reason and one of
the two finding classes are required. The action is distinct from
clearing a restriction. The first finding suppresses automatic
annotation of future reports. Further findings require operator
screening before a new case opens.

**Review case log** previews the current public entries for the merged
case. The operator still sees the selected reporter outside that
preview. Each page checks the operator, case clearance and log head.
A filing or pending screen contributes no public decision. Case
classification and per-target eligibility still govern visibility.

A signed operator action hides or restores target usernames across the
case. A later log entry invalidates a stale action. The private reason
does not appear in the public projection. Earlier hashes and decisions
remain in the log. Additional disclosures stay disabled. This private
panel supplies no public endpoint or policy enabling disclosure.

Run `node --experimental-transform-types --test test/account-case-review.test.mjs`
and the Chromium exercise in [account-notifications.md](account-notifications.md)
in Fleet.

## Private responses to takedown decisions

A delivered notice lets an individual owner authorize one active ID
account to act for them on that exact decision. The owner signs the
account ID and a private reason. They can revoke access at any time.
The representative opens **Owner notices** with their own account and
signs with their own key. They get the owner projection for that ruling,
never the operator's history, contact, evidence or other notices.

An owner or authorized representative can sign a private plea or apology.
It appears in **Counter review** with its own signer. It does not start
a dispute, change a deadline, lift a suspension or add another appeal.
Counters and appeals still use the same dispute machinery and evidence rules.

An accounts administrator with private clearance can sign a reasoned
restriction on pleas and appeals for one user. The default is open.
Restrictions apply to responses by the signer or on behalf of a restricted
owner. Reading a delivered notice, revoking a representative, reporting
abuse and signing in remain independent. Login restrictions do not impose
this restriction. All controls use the same private SQLite catalog.

## Stage metrics in private PM and ID

Set `host.stageMetrics` to true in an authenticated review mount to
offer **Stage metrics**. This page uses the existing same-origin
administration POST. The request carries only `op` set to `stages`
and `owner` set to the current account. Keep the response uncached.
Abort the mount on account, role, assignment or surface changes.

The service requires the direct operator, private clearance and a
separate `metrics` permission before collecting and again at delivery.
A runtime editor or PM site operator has no metrics access by default.
The metrics role grants no edits. The trusted `stagePlan(actor)` binding
returns the options for one [approved comparison](run-admin-stages.md).
The service must fix membership, filters, retention, read cadence and
the access signal. Every partition and the administrator must still
authorize the read. A denied refresh clears the previous result.

Both apps display the same redacted stage costs, transfer percentiles,
window and loss warning. Site selection identifies the scope of the
comparison without exposing deployment or instance IDs. Browsers have
no controls over the measured group or cutoff. The private fixture
uses a fixed clock and two synthetic contributions. No public route,
live assignment or PM offline cache is configured.

For Fleet verification, run the following from `pkgs/id-explorer`
with Chromium available.

```sh
node --experimental-transform-types --test test/account-administration.test.mjs test/run-admin-stages.test.mjs
node --experimental-transform-types test/account-review-browser.mjs
node test/run-dashboard-browser.mjs
```

## Link an access decision to a mixed case

An operator can open a signed **Referred for account action** report
and choose **Review access for this case**. The PM and ID views offer
the same separate controls for sign-in, profile visibility and responses.
The operator chooses a rationale class and signs the exact target,
case, report, referral, prior decision and private reason. Filing or
referring a report alone has no effect on access. An ordinary access
change outside this view carries no case link.

In the same trusted catalog, set the administration trust callback
`prepareAccountDisposition` to the function of the same name returned
by `createTakedownHost`. Enable `host.caseDispositions` on the shared
review panel when both services are connected. Each linked action requires
an existing graph case matching the attested matter. The catalog verifies
both report signatures and home receipts, current private review rights
and the corresponding administrator role. A restoration must reference
the same case item. A failed case write rolls back the access change.

- The intake service requires a synchronous
  `reportConnection({ actor, account, caseId, report, connection })`
  for network decisions. Return the stable graph proof of the exact
  connection assignment at review and commit. No request header or raw
  address supplies that proof.
- Public visibility requires an internal case and an explicit
  `publicAccountDecision({ caseId, scope, id, account, event, action })` projection
  both at decision and on each read. Return those exact fields plus
  `classification: "public"` and the current eligible account alias as
  `username`. The ID is a scoped commitment to the private report and
  subject. Network events omit all aliases. Current case anonymization
  and alias changes suppress user names. The projection excludes IPs,
  connection tokens, account IDs, private reports and operator notes.
  These events cannot authorize a peer notice or graph suspension.

Run the account report, administration and case review tests alongside
the shared Chromium review exercise. The fixtures use temporary account
catalogs and synthetic network projections.
