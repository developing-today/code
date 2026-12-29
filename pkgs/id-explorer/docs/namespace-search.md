# Trusted namespace search

`new NamespaceSearch(authority, trust)` connects the private account
catalog to the pure ranker. `await search.resolve(query, reader)` takes a
name and optional kind, signature and stable namespace ID. The host
authenticates the reader. The result contains the winner, ranked rows
and the ranking trace, including the admission policy ID. A missing
eligible answer has a null winner. Changes to the observed index,
policy, reader ceiling, weights or snapshot during verification cause a
`stale` refusal. Retry using a fresh authoritative view.

An explicit namespace bypasses global scoring, social lookup and weight
selection. For an exact historical binding, pass an explicit namespace
and a third argument `{ pin: { binding, target } }`. Both IDs must match
the retained record. A withdrawn pin cannot float to a different object.
The result distinguishes the current ownership era from the signing
era in `bindingEra`. This service confers no permission to run, replace
or publish the returned object.

## Local takedowns

A catalog with intake enabled checks local decisions on the signed
namespace, path, binding, and each verified descriptor and byte hash.
The path may differ from the discovery alias. The resolver checks the
requested type and evidence before adding marks to `trace.takedowns`.
The trace contains only the scope, state, rationale class and annotation
label. A suspension excludes the match before scoring or public activity
lookup. An annotation leaves it eligible. Global lookup can return another
eligible candidate. An exact suspended pin remains unresolved.

A new namespace publication checks the signed target ID, path and
namespace before signing and again at insertion with the new binding ID.
The release service still verifies the full dependency and byte closure.
Suspending one binding leaves other bindings, retained history, grants
and revocations intact. A peer notice alone has no effect.

## Typed lookup at a chosen home

Configure `trust.federation` as the private `NamespaceFederation` on the
same authority. Call `search.resolveIn(reference, query, reader, options)`
with a local spelling, `spelling@home`, `{ raw, home }`, or an exact
namespace graph ID. The query takes `name` and optional `kind` and
`signature`. Supply an exact historical `options.pin` as above. Query
data cannot choose the registry, approval threshold or home pins.

An unknown or inaccessible root returns null. A recognized root with no
eligible publication yields a null winner. A successful trace adds
`scope` with the namespace, home, original claim proof ID and current
mirror registration ID, which is null for a local root. The search never
falls through to a different home, a global rank or a server default.

The in-process name guard from `federation.prepare` retains the exact
alias or mirror during asynchronous evidence reads. A lost home pin,
expired registration or redirect, changed ownership era, or withdrawal
of reader eligibility stops release. Discard stale answers and repeat
the complete lookup. These private APIs add no public endpoint.

## Discovery and authority

Provide a real `NamespaceSignals` instance as `signals` and, for
recognized foreign roots, `MirrorSignals` as `mirrors`. The other host
inputs are synchronous, trusted catalog projections. Keep them outside
the request and the guest runtime.

- `index(query, reader, pin)` returns at most 1,000 eligible discovery
  rows containing `namespace`, the actual stored `path` and the signed
  record ID in `binding`. The index must verify the exact association
  between query name, path, type and binding. For example, the
  canonical query name `qotd` may map to the operator's path `today`.
  A local unpinned row must match the catalog head at that path. Only
  the permanently reserved operator roots can supply canonical answers.
- A foreign row adds `registration` and the current verified home
  publication in `record` with `signed`, `receipt` and `chain`. The
  host verifies the current foreign path head or the requested pin.
  The bridge checks the registered home, publication signature,
  countersignature, current owner and era. `current(registration, reader)`
  must confirm live quorum recognition and home trust. The foreign
  namespace remains read-only.
- `eligible(namespace, reader)`, `ceiling(reader)` and the signal
  providers enforce discovery, access and current eligibility. An
  additional `exists(target, classification)` check can require local
  availability. An expired registration or withdrawn root is ineligible.

## Evidence for each object

`evidence(scope, reader)` reads the host's independently verified
publication, custody and release evidence. Bind every returned stamp
to all scope fields. They are `namespace`, `home`, `era`, `bindingEra`,
`name`, `path`, `binding`, `target`, `policy` and the object `id` being
checked. The target is the exact root throughout traversal.

| Stamp fields                                     | Required host evidence                                                                                          |
| ------------------------------------------------ | --------------------------------------------------------------------------------------------------------------- |
| `status`, `classification`, `expires`            | Verified and public, with an exclusive expiry in milliseconds                                                   |
| `authority`, `provenance`, `custody`, `verifier` | Graph IDs of verified binding authority, publication evidence, durable custody and the tested verification path |
| `file`, `bytes`                                  | Graph descriptor and exact file bytes as a Uint8Array                                                           |
| `complete`, `retained`                           | Both true, including authorization and retention for all required dependencies                                  |
| `dependencies`, `dynamic`, `effects`             | Complete arrays of exact graph IDs, including empty arrays                                                      |
| `executable`                                     | Boolean, with `approved: true` and an exact `build` ID for every executable                                     |
| `kind`, `signature`                              | Verified type and exact signature of the root, or null for an absent signature                                  |

The bridge verifies graph descriptors and file bytes and walks the
approved build, static dependencies, dynamic dependencies, effects and
graph edges. A closure exceeding 512 objects, 4,096 listed edges or
64 MiB of file bytes is ineligible. The host derives these facts from
verified records. An upstream assertion or a guest-supplied evidence
object is insufficient. Missing material must be verified and admitted
by the publication service before search. Search never uploads anything.

## Scoring

`policy(reader)` returns the active admission policy ID. For global
queries `weights(reader, kind)` supplies the published effective version
and values, with null kind for generic lookup. `social(scope, reader)`
may supply private scoped observations after admission. The scope
includes kind and signature. Keep personalized traces reader-scoped.
Optional `snapshot(reader)` pins the ranking mode and its state ID,
as-of time and precision when applicable. The default mode is live.
Only the host may provide pinned metric extensions. The final read
rechecks policy, weights, binding authority and evidence expiry before
releasing any result.

## Private account relationships

The private catalog can call
`search.resolveForSession(accounts, request, query, options)` on a
`NamespaceSearch`, including one created by `publishedAppSearch`.
Use the same `PublisherAccounts` instance that owns the search authority.
Set `trust.socialOrigin` to the host's exact HTTPS origin. The method
requires a same-origin POST and derives the reader from the active
direct session. A guest or switched identity cannot use it. Nothing
mounts a route. Keep the answer and its score trace private to the
requesting account.

The host supplies a synchronous, read-only
`trust.personalize(reader, namespace, owner)`. Return `true` only
while the reader has permission to use their own relationships for
this namespace and owner. Missing permission stops personal ranking.
The ordinary discovery, classification and object checks still run first.
A verified owner comes from the current signed ownership era. A delegate,
an earlier owner and a foreign account with the same spelling cannot
claim that relationship. Explicit lookups and canonical candidates skip
scoring. Mirrors and group owners receive no local relationship facts.

This method uses the live directory in place of the optional `social`
callback. It awards `own` to the current individual owner, `friend` for
an accepted pair, and `contact` for either that pair or the reader's
outgoing follow. An invitation alone earns neither signal. Blocking
removes the pair. A reader's block suppresses the reader's follow.
The peer's own bookmarks and block list are never consulted. No
relationship grants access or implies verified trust. Search reads no
messages, nicknames or invitation tickets.

Use live mode for personalized scoring. The session, permission, owner
and relationship values are checked again before delivery. Retry the
entire lookup after a stale result. A pinned or historical ranking must
use independently captured observations through the regular resolver.

## Optional delegation signals for live sessions

A private host can supply a synchronous
`trust.personalizeDelegate(reader, scope, owner, delegate)` in addition
to the owner permission. Return true only for an authorized reader and
publication, including its kind and signature. Scope includes the query
name, signed path, namespace and home, era, binding, target and policy.
Use the same pinned `key(actor)` and `ceiling(actor)` checks as the
private namespace catalog. Neither the query nor a weight grants access.

`delegated` applies only to the admitted binding signed by a delegate.
Each grant must still be active in the current era. Its prefix must
cover both the signed path and the queried alias. A manager's grant and
each narrower grant must pass the same scope rules as publication.
Expiration, revocation or a changed issuer key removes the credit.
Historical bindings remain readable under their existing policy.

`delegateFriend` adds weight for an accepted pair between the reader
and that publication's delegate. No other person's contact list is read.
A pending invitation or a follow is insufficient. This does not transfer
ownership or the owner's relationship signals to a delegate. Without
permission both delegation inputs stay unknown. The checks run again
before delivery and no delegate ID or grant history enters the answer.

## Optional Atlas trust for live sessions

A private host can set `trust.atlas = atlasRanking({ env, permitted, publication })`
from `src/namespace-atlas.mjs` for `resolveForSession`. The default is off.
This adds no public route and does not enable the production Atlas gates.
The existing deployment and owner approvals in #30923 and #31062 still apply.

The host's synchronous `permitted(scope)` must explicitly authorize sending
this reader's query name to the bound service. Scope contains the session
reader, name, policy, classification ceiling and origin. The grant and
session are checked again after I/O and before delivery. Use the private
`PM_SEARCH_DOOR_SVC` binding and `ATLAS_DOOR_TOKEN`. The door receives only
the name, reader and count. It must echo both reader and query and return
one successful Atlas group. Up to ten exact session identifiers from
the PM worker's title field can serve as hints. Neither hit scores nor
snippets determine trust. There is no external URL fallback.

Supply a synchronous, read-only `publication(session, scope)` returning
null for unknown or unverified hints. The host must independently verify
the Atlas ID graph stamp, its active mapping from one principal to the
current person and the publication proof. Never derive the graph key
from an account or accept evidence from a client or hit payload.
Return the session, reader, name, policy, source (`graph`), sensitivity,
excluded flag, owners array, principal, owner, trusted flag, proof ID,
expiry (`expires`, epoch milliseconds), home, namespace, era, binding,
target, path, kind and signature. The mapping must stay current on reread.

Only an admitted, matching publication in the current ownership era can
receive trust. Its sensitivity must be public or internal and within the
reader's ceiling. Verified trust also requires the registry's verified
class. Friend trust requires an accepted relationship. Explicit and
canonical candidates and mirrors receive no Atlas weight. A stale scope
or changed observation aborts the lookup. Retry with fresh evidence.

## Optional public interactions for live sessions

Configure `trust.publicInteractions` only for a private host with one
authoritative, current public graph D1 index. Omit it when the host has
only a partial archive, a lagging replica or an incomplete shard. Supply
these three members.

- `db` is the public graph D1 binding. The lookup sends only admitted
  object IDs and a row limit. It sends no cookie, account or query name.
- `permitted(reader, scope)` must synchronously return true for this
  reader and exact local publication. The scope includes the namespace,
  home, era, binding, target, path, kind, signature and policy. Only
  public current-era bindings with verified object closure qualify.
- `visibility(reader, scope, event)` must synchronously return
  `"public"` only if the authenticated source, actor, action and all
  listed direct links remain eligible and publicly visible under current
  policy, including takedowns. The event contains their IDs and the
  server timestamp. The host must enforce current access independently.

Ranked contributions from this source carry `source: "public-interactions"`.
Here `uniqueUsers` means distinct signed-in accounts that publicly
interacted with the exact object. Their earliest eligible interaction
sets first-seen time and each distinct publication adds one activity.
These counts cannot establish visits, downloads or executions.
`comments` counts direct comments and replies. `links` counts distinct
incoming edges reconstructed from the authenticated actions. A comment
can contribute to all three signals. A target's own publication, an
unrelated imported link and a retry add no weight. Account IDs, event
IDs, excerpts and individual timestamps stay out of the ranking answer.

The host reads at most 16 eligible candidates and checks for overflow
after 128 indexed event references per object. An over-limit lookup or
object leaves those measurements unknown. The host verifies action and
publication identities, rechecks the event rows after scoring, and
rechecks the session, permission, visibility and publication before
returning a live answer. Retry a changed or withdrawn projection from
the beginning. The two reads do not establish a historical snapshot.
