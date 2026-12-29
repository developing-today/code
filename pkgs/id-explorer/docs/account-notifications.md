# Private account notifications

The account catalog owns one inbox per active ID. PM and ID can use the
same `AccountNotifications.handle(request, command)` interface. Each
command includes the active ID in `owner`. Reads, marks and follows
require an authenticated same-origin POST. Changing an active identity
invalidates a request issued for the previous one.

- `follow` takes a `kind` of `user`, `thread` or `chatroom`, its stable
  `subject` ID and a Boolean `enabled`. The host checks current visibility.
  A user uses an ID account key. Threads and chatrooms use graph IDs.
- `follow-state` takes up to 64 `topics` containing only `kind` and
  `subject`. Each position returns a Boolean for this account's current
  follow state or `null` when the topic is unavailable. The catalog checks
  current access before looking up each subscription. It never lists
  stored subjects, labels or follow times.
- `inbox` returns a page in descending delivery order. Pass the last
  visible item ID as `before` for another page. The maximum page size is 64.
- `priority` pages through retained delivery receipts with the same cursor
  rules and read state. The caller must be an active operator with private
  clearance. The cursor must itself be a visible priority item. The catalog
  filters before pagination and checks current access for each reference.
- `resolve` takes an item `id` and returns its current authorized projection.
  This lets a card open even after new arrivals move it off the page. The host
  must recheck access when opening the underlying record.
- `mark` takes the item `id` and Boolean `read` value. A mark changes
  only this account's state. The same authorization applies as for reads.

An activity can match more than one follow but appears once. A new follow
starts at the current event sequence and time. Unfollowing hides an item
if no other follow still matches. A later follow does not replay the gap.
Existing publisher and league follows remain independent opt-ins.
Reading always checks the current topic permission, event permission,
operator role, classification and any later increase in case sensitivity.

## Trusted sources

Only the owning host calls `recordSource(ref)`. It resolves a trusted
projection from `notificationSource(ref)`. The community projection
contains activity or comment IDs and permitted routing keys. A user
review or permanently retained delivery contributes an opaque review
reference only. The host checks current visibility with `canFollow`,
`canReadActivity` and `canReadReview`. No notice carries a reporter's
identity, message body, private claim details or evidence.

Takedown intake records content, namespace, regular copyright and official
DMCA form notifications in the filing transaction. Held reports enter
screening. The same notification opens the case once approved. Existing
account reviews use the user category. Retained DMCA receipts use the
priority destination. The [private mail importer](../mail-private/README.md)
delivers a receipt for each retained email, including malformed mail.
The importer requires its own private deployment. The public HTTP handler
refuses receipt writes. Neither the importer nor the inbox initiates a
takedown or sends a message to the sender.

## Authenticated account host

The [account handler](account-takedown-host.md) connects the existing
signed forms and account reports to the same inbox as the review panel.
Use `takedownTransport` for the account commands. The active session
and current grants determine whose inbox, priority list and read state
the caller can see.

For existing private delivery receipts, supply
`trust.notificationSource(ref)` and `trust.canReadReview(actor, ref)`.
Only the owning server calls `host.recordSource(ref)` after retention.
The resolver must return the exact opaque reference, source, class, kind
and timestamp. A retry of the identical receipt yields the same card.
The browser has no command for inserting receipts or posts.

For the private importer, bind `mailSource(accounts)` from
`src/mail/account.mjs` as the retained-delivery resolver on that same
catalog. Preserve any existing resolvers for other notification kinds.
Pass the private `Mailbox` namespace as `mailboxes` on the account host
and provide `trust.canReadMail(actor, ref)` in addition to the normal
review checks. The mailbox independently checks its roster and records
each access. Keep that binding off the public front end.

On either authorized top-level panel, supply `mailEvidence: true` and
`downloadMail` from the current session's `takedownTransport`. Opening
a priority email shows only extraction status, sizes and review warnings.
An explicit action downloads the original or a selected part as an opaque
binary file. Hosts without the option retain their own `open` handler.

Private ID and PM panels can use `readCircle` from
`takedownTransport(principal)` alongside its `call` method. Both requests
must reach the same authenticated catalog. The panel checks the current
notice route before and after loading the selected post. The reader
sends only a same-origin object read. The panel shows the post as plain
text in a dismissible dialog and discards it on sign-out. Hosts without
the reader retain their own authorized `open` handler.

Set `circleFollows: true` on the catalog host and in the panel to use
Circles for community activity. Supply `trust.canFollow` and
`trust.canReadActivity` alongside the current ceiling. Pass
`host.indexCirclePost` as the sixth argument to the existing
`circleResponse` on the same SQLite catalog. This makes post creation
and inbox indexing atomic. The account handler provides `circle-choices`,
`circle-topics` and `circle-open`. For an activity link, call
`circle-open` with the current `owner` and notification `id` and pass the
returned object command to the authorized Circles reader. The reader
rechecks membership before returning content.

Run `test/account-host-notifications.test.mjs` in Fleet for the combined
account path. It exercises actual posts, signed filings and a synthetic
retained receipt, without accepting or delivering mail.

## Private web harness

Run `CHROME_BIN=/path/to/chrome node --experimental-transform-types test/account-review-browser.mjs`
in `pkgs/id-explorer` with the package dependencies installed. Playwright
intercepts the ID and PM `.test` origins in memory. Chromium uses the isolated
workerd account fixture and fresh identities. No mailbox, deployment, public
route or production credentials are needed.

- The ID harness mounts `mountTakedownForm` at `/dmca` and `/takedown`.
  Both paths confirm the resolved target before asking the device to sign.
- `mountAccountReview(root, { app, host, signal })` renders the same inbox,
  screening and review controls in `pm` and `id`. Set `data-account-ui` on
  the root and load `src/account-review.css` in the authenticated top-level
  host. The app changes styling only. Every action uses catalog authority.
- The admin view includes a Priority review page in both apps. It shows
  authorized opaque receipts, including previously read ones. Read state
  alone cannot dispose of a review or change any enforcement decision.
- The host supplies the current principal, a private signer, permitted
  follow topics, and adapters for authorized catalog and filing requests.
  ID and PM check follow state on mount, inbox refresh and each change.
  Only accessible options appear, each with its current state and one
  action for the selected topic. Labels stay on the host.
  Abort the mount when the account, authorization or view changes. Keep
  documents private and uncached and prevent embedding. Opening an
  activity, account review or retained delivery requires a host that
  independently checks current access to the referenced record.
- A reviewer must explicitly reveal restricted contact, choose a decision
  and supply a reason. Operators can sign an immediate delivery or sign
  one bounded delay backed by current evidence of ongoing fraud.
  No transport outside the local fixture is exercised.

## Private takedown notices

A signed grant or suspension creates a due notice in the private operator
outbox. Only an operator's signed **Send owner notice** action delivers
it to the affected owner. The action deposits one account notification
and records its receipt in the same transaction. Older signed sends can
be indexed on an authenticated inbox read. Reading never sends a notice.

Operators see a reminder for due notices on the shared inbox, even after
the original report is marked read. A signed delay for ongoing fraud
takes the notice out of the due queue. Expiry, loss of fraud evidence
or supersession makes it due again. These state changes cannot replace
the operator's signed send. There is no timer, mail or external push.

Both ID and PM recheck the affected owner or group representative and the
current case classification on each read. Opening the card resolves the
exact decision again, even if it has moved off the first page. Screening,
extensions, lift decisions and outcomes surface separately without exposing
the report, evidence, private reasons or accuser to the owner. A counter or
appeal keeps the current restriction until a signed ruling changes it.

This covers the notifications and takedown slice of #32553. The harness
uses signed account reports and synthetic delivery references. Real host
mounts, production activity adapters, live mail and wider PM administration
remain separate work.

## Private account reports

The authenticated ID or PM host supplies a list of permitted
`{ id, label }` entries in `host.reportTargets`. The form displays the full
selected account ID, clears the reason and optional evidence on target
change, and uses the current account signer. Only the trusted catalog
chooses which accounts and evidence the reporter may reference.

- Bind `reportUser` and `reviewUser` to the corresponding methods on
  `TakedownIntake`. Each receives a same-origin POST and one signed
  command. Provide `reportableAccount(actor, target)` returning a verified
  `{ id, proof, classification }` or no result. Also provide the normal
  standing, evidence, key and classification checks.
- A filing requires a current account in good standing, a different
  active target, a reason and up to 32 distinct graph references. Its
  immutable home receipt and private notice commit together. The inbox
  shows only an opaque reference until the operator opens it.
- A trusted `accountReportMatter(event)` may identify the same normalized
  matter used by graph intake. This binds the common case ID into the
  home attestation. Returning no matter keeps the report independent.
  Reporters cannot choose the matter. A shared target alone is insufficient.
- Bind `accountReport` to `intake.accountReport(request, input.id, input.after)`.
  A direct operator session needs private clearance and the current
  `canReadReview(actor, id)` grant. The catalog verifies both signatures
  before showing the reporter, target, statement and evidence. It verifies
  every related report and its individual ruling before returning a summary.
  The next cursor is an authorized filing ID. Hidden reports supply neither
  cursor nor count. Each page contains up to eight related reports.
- When graph filings share this case, the private operator may open them
  through the existing `reports` route. That route independently rechecks
  the operator and the current case classification. No account details
  or account counts enter a graph receipt or its public projection.
- To navigate from graph review back to personal reports, the private
  operator page requests `reports` with `includeAccounts: true`. With
  private clearance and current review grants on both filings, the
  response can include a separate `accountReview` reference to the first
  accessible account report for this case. The default page omits it.
  Opening the link verifies the account report and checks the exact graph
  filing again before displaying identities or evidence. A stale link
  cannot silently select a different account report.
- An independent operator can sign a referral or dismissal with a
  reason. A second decision cannot replace it. Reading a notice leaves
  the report pending. Any change to sign-in, response access or profile
  visibility requires its own separate administration decision.

These reports have no automatic enforcement, public log entry or email
delivery. Graph takedowns retain their four original scopes and procedures.

## Private Circles integration

An isolated host can use actual Circles activity in the account inbox.
It must use one catalog for Circles, topics, events, follows and read
state. The public Worker still uses its original notification callback.

1. Use `new CircleActivity(accounts, policy)` with the host's current
   classification ceiling, follow permission and activity permission.
   In this mode Circles supplies community activity. A separate trusted
   `reviewSource` can still resolve authorized account-review or retained
   delivery receipts. The catalog validates the source and class.
2. Pass the instance's `bindings()` alongside the same ceiling and review
   policies when initializing the private account inbox. Supply
   `indexPost(inbox)` as the sixth argument to `circleResponse`.
   Indexing runs synchronously inside the post transaction. A failure
   rolls it back, and retrying the same nonce creates no duplicate.
3. To let readers choose topics directly in ID and PM, opt into
   `host.circleFollows = true` on the private review host. Map
   `circle-choices` to `choices(request, { owner, circle, before })` and
   `circle-topics` to `topics(request, { owner, circle, post })`.
   With only the owner, choices lists available rooms. With a room it
   pages through 16 readable post references at a time. Match the short
   ID and time shown in Circles. The picker receives no message text,
   attachments or member list. It can start without preselected topics.
   Resolve follow options with `topics(request, { owner, circle, post })`.
   A room matches new posts in that circle. A thread matches direct
   replies, as in the existing Circles timeline. Following an author
   matches their posts and comments only in accessible circles. No
   historical posts are copied into the inbox.
4. Reopen a notification with `open(request, inbox, { owner, id })`.
   Pass the resulting command to the authenticated Circles object reader.
   It checks membership again before returning message content. The
   inbox stores no message, attachment, room name or discussion URL.
   Abort the view on account or permission changes.

Run `node --experimental-transform-types --test test/circle-activity.test.mjs test/circles.test.mjs`
and the Chromium command above in Fleet. The integration uses isolated
accounts and actual SQLite Circles operations. It adds no public
binding, live delivery or mail transport.

## Transaction delivery

The optional private host sets `trust.transactions` to the registered
`ledger`, its pinned `authority`, `walletFor(actor)`, a synchronous
`canRead(actor, wallet, unit, tx_id)` check and optionally
`facts(actor, unit, tx_id)` for settlement-time multi-stage and
offline-party facts. Never infer presence from a missing signature.

An authenticated `sync-transactions` with `owner` and `wallet` reads
one page of the wallet's actual statement and verifies the authority
signature on each result. It returns `more` for catch-up. Failed
payments are eligible only for the authenticated submitter present
in the ledger statement. A retried page produces no duplicates. The
private index stores no amounts, raw failure reasons, counterparties,
provider records, approval credentials, signatures or private terms.

Pass `transactions: { wallet, enabled, mode }` on inbox, resolve and
mark commands to include matching transaction notices. This selection
can only filter items. On every read the catalog checks the original
recipient, active root wallet, private clearance and current per-item
access. A selection never gives access to another wallet's notices.

To enable presentation in ID and PM, supply `host.transactions` with
the authenticated wallet as `user` and an optional display label. The
account signer enables [shared signed preferences](transaction-notifications.md).
Without a signer, the harness keeps its local device controls. A custom
preference store remains available for independent trusted hosts.
The host's `open` receives only the authorized reference, transaction
ID, unit and outcome alongside ordinary notice metadata. Recheck
access on that destination independently. The host owns cancellation
on logout or a wallet change. Delivery runs on inbox refresh. Nothing
pushes externally, edits payments or removes unsigned receipts.

For a trusted top-level wallet on HTTPS, set `host.transactions.receipts`
to the [receipt inbox](../src/payments/recording.md#private-receipt-inbox)
configuration for the same unit. Supply its pinned `authority`, `unit`,
`current(account, unit, tx_id)`, `phase(tx_id)` and optional
`signEscalation(record)`. Keep this configuration stable for the session.
The account panel supplies the authenticated wallet, transaction ID
and lifetime. Only settled notices for that unit offer **Review receipt**.
Opening it rechecks the notice and the wallet's current queue separately.
It signs nothing. **Open transaction** remains available independently
for ordinary history, including failures. The receipt view closes on
navigation, refresh or sign-out.
