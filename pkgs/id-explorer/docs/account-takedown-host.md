# Takedown intake on the account catalog

Create one `createTakedownHost(accounts, { origin, trust, admit })` for
each trusted origin in the shared account catalog. Use the same `PublisherAccounts` instance and SQLite
storage as sign-in. The origin is a configured HTTPS origin. Route only
POST requests for `/takedown`, `/dmca` and `/private/takedowns` to
`host.handle(request)`. Preserve the original request, same-origin header
and account cookie. Keep the handler outside guest execution. A direct
sign-in is required. Switching to a linked account cannot confer a role.

The synchronous `admit(actor)` callback charges the signed-in account
before the handler reads up to 100,000 bytes of JSON. Bind the existing
catalog's per-account rate policy. The host also needs these independent
sources of authority for `trust`.

- `key(actor)` resolves a current verified signing key. Never treat an
  arbitrary account identifier as a key. `operator(actor)` checks the
  explicit review role. `ceiling(actor)` and `goodStanding(actor)` use
  current account grants.
- `subject`, `evidence` and `assess` resolve authoritative graph references,
  classification, matter, grounds, credibility and evidence tier.
  `objectOwner` resolves the affected owner. `reconsider` checks stored
  results inside the restoration transaction.
- Configure separate rights, group, fraud, dispute, peer and notification
  projections for the features in use. The host never derives these from
  a browser request. Keep exceptional identity disclosures disabled.

Use `host.policy` with authorized graph references when resolving, packing,
publishing or ranking locally. The browser cannot query this object or
supply a peer packet. A suspension adds an outbox item. Only an operator's
signed **Send owner notice** delivers it to the owner's account.

## ID and PM clients

In the authenticated top-level application, construct
`takedownTransport(() => host.principal())` for the current account.
Use its `submit` with `mountTakedownForm` and its `call` for the review
panel's takedown, private user report, notice and notification commands.
The host still supplies confirmation, signing, claim resolution and
navigation. Abort the view on account
change and create a new transport. Both clients must use the same
catalog through their own trusted same-origin hosts.

The adapter installs no Worker routes or roles. Production setup still
requires those host bindings, trusted sign-in admission, and the
appropriate operator and evidence sources. It does not receive mail.
Run `test/account-takedown-host.test.mjs` in Fleet to exercise the real
device sign-in, signed form, review queue, local serving policy, owner
delivery, account switching and access refusal with an isolated catalog.

## Share administration with the review panel

For private PM and ID views backed by the same authenticated catalog,
pass both hosts the same server-side `bindAdministration` function. The
host supplies its verified case link. Reuse one long-lived administration
service across both origins and connected execution leases.

```js
let administration;
function bindAdministration({ prepareAccountDisposition }) {
  return (administration ??= new AccountAdministration(accounts, catalog, {
    ...administrationTrust,
    prepareAccountDisposition,
  }));
}
const review = (origin) =>
  createTakedownHost(accounts, {
    origin,
    trust,
    admit,
    bindAdministration,
  });
```

Use fixed, separately configured origins and the same intake policy.
Each surface signs in directly on its own origin. Never copy a cookie
between them. Pass the current `takedownTransport` methods to
`mountAccountReview` in both apps. The same private POST now handles
`administration`, notifications and case review. Marking a report read
has no effect on a referral or restriction. The [administration
service](account-administration.md) rechecks its own roles and signed
decisions separately from the intake operator check. A missing binding
disables the command. A writer for a different account service is rejected
when the host is constructed.

Fleet runs `test/account-administration.test.mjs` for signed curation
across separate sessions, and `test/account-review-browser.mjs` for
the mobile ID referral, PM decision and redacted log. Both use isolated
catalogs with synthetic authority.

## Optional public log

To serve signed decisions from this same catalog, configure
`trust.publicTarget` to recheck current public eligibility and supply
a separate synchronous `admitPublicLog()` rate budget. Mount only
`GET /takedowns/log` for anonymous readers. Without this callback the
path returns 404. A denied read receives 429. The reader does not use
the account cookie or the private account budget.

The [pagination contract](takedown-forms.md#public-decision-log) also
applies to this host. Never cache pages. Withdrawing a public target,
changing its alias or anonymizing its case affects the next read.
Merging a private item hides the entire case. The local serving policy
and private signed records remain intact.

## Open the private review page from PM or Launchpad

Bundle `src/private-account-review.mjs` and `src/account-review.css` in
the authenticated host only. Call `installPrivateReview` after the PM
Console header or ID Store bar is mounted. Neither public shell installs
the entry. The origin map must come from host configuration. The active
session supplies the principal, signer and supported panel operations.

```js
const detach = installPrivateReview({
  origins: { pm: pmOrigin, id: launchpadOrigin },
  host: reviewHost,
  current: (app, principal) => session.canReview(app, principal),
  signal: session.signal,
});
```

Use distinct HTTPS origins and a synchronous permission check. Revoke the
session signal immediately on sign-out, identity change or loss of access.
Detach before replacing the shell. Each open reloads the inbox over the
current origin's uncached private handler. The PM page cache and offline
action queue do not participate. The server still authorizes each request
and checks each signed decision.
