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

## Verification

Run `node --experimental-transform-types --test test/account-administration.test.mjs`
and the Chromium command in [account-notifications.md](account-notifications.md).
The fixture uses synthetic device identities, its own SQLite catalog and
two private browser surfaces. It exercises real catalog projections and
namespace resolution before and after a signed policy change.

No public routes, live roles, PM infrastructure controls, payment approvals,
external messages or production services are enabled here.
