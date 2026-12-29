# Resolving a dependency under #32435

The private host creates a `NamespaceOverrides` instance with the account
authority and its trusted policy and verification adapters. It calls
`resolve` for fresh play and `replay` for an exact recorded answer.
Neither entry point is an HTTP route. A resolution identifies an object.
The sandbox still enforces admission, effects and resource limits.

## Authenticated inputs

The host supplies `{context,app,user,device,query,records,previous?,confirm?}`.
App and device are graph IDs. A user is an authenticated account ID, or
null for an anonymous local run. The host obtains the complete set of
app, server and local records independently of guest code. The query
contains a graph path in `name` and optional kind, signature and namespace
ID constraints. The host prepares the authorized #32463 ranking once
for this query. No issuer can escape a supplied namespace or type.

Use `signOverride(privateKey, input)` with an Ed25519 key. It signs
the canonical `id.namespace.override/v1` event with the schema and a
newline as the domain prefix. All times are integer UTC epoch milliseconds.
Each event has an issuer, scope, mode, nonempty reason, inclusive
`issued` and exclusive `expires`. The issuer determines the trusted key.

- A user record must bind both the authenticated user and device.
- An app record must bind its app ID and may request `confirm: true`.
- A server record uses the configured authority for its scope.
- Scope always includes `name`. Use an exact graph path, a path prefix
  ending in `/*`, or `*`. Optional context, app, user, device, namespace,
  kind and signature fields must each match exactly.

| Mode               | Extra field | Selection                                                        |
| ------------------ | ----------- | ---------------------------------------------------------------- |
| pin-exact          | target      | Exact object graph ID                                            |
| pin-version        | version     | Exact normalized numeric version or identical opaque label       |
| replace            | target      | Authorized replacement object graph ID                           |
| float-newest       | none        | Newest eligible version                                          |
| float-within-major | version     | Newest in the configured branch of that version                  |
| float-ranked       | none        | Highest eligible #32463 result                                   |
| float-lineage      | lineage     | Newest eligible object with verified ancestry from this graph ID |

The host's synchronous `eligible(row,request)` must positively attest
the exact signed binding, visibility, object bytes, retraction status
and applicable verified dependency closure. It receives every candidate
from `ranking(request)` and any additional authorized historical rows
from `alternatives(request)`. The latter must not repeat ranked bindings.
The optional lineage verifier is `lineage(row,ancestor,request)`. Missing
or denied evidence cannot authorize a selection. Failed pins refuse
resolution. The resolver never looks up an unapproved substitute.

## Context policy and composition

The prepared admin reader `policy(context)` supplies a policy version
graph ID and settings. Scheme 1 and first-match composition are initial
defaults. A context can list several distinct strategies in order.

1. **ladder** tries signed device-user, server and app records, then the
   signed ranked default. Within a tier, the most specific record wins.
2. **specificity** prefers exact names, then deeper segment prefixes,
   then a wildcard. Within each such group it prefers more constrained
   scope dimensions, then the ladder. Remaining ties in either scheme
   prefer later issuance and then ascending ASCII signed-record ID.
3. **ranking-led** intersects all matching exact and version pins. For
   the remaining candidates it starts with the #32463 integer score.
   A float or replacement adds a preference for its selected target.
   Only one preference per issuer tier counts. The published
   `OVERRIDE_PREFERENCES` vector assigns 1,000,000 points each to the
   user and server and 500,000 to the app. Its immutable
   `OVERRIDE_RANK_VERSION` commits to the vector. An admin may supply a
   complete replacement vector of nonnegative integers up to one billion
   per tier. Each weighted proposal records the effective version, pins,
   surviving bindings, base scores, contributions and totals. Weighted ties
   use ascending ASCII binding ID, then target ID. With no hard pin and
   no positive contribution to the top weighted score, the proposal keeps
   the prepared #32463 order and requires an eligible ranked head. This
   preserves canonical answers, explicit namespace heads and ranked ties.
   The signed score list always starts with the selected binding.

Every configured strategy evaluates against one prepared snapshot.
`first` chooses the first proposal, `consensus` requires unanimous target
agreement and `majority` requires more than half. A composed winner must
survive every hard ranking-led filter. The ledger preserves all proposals.

The policy controls `stable`, `pre1` and `nonSemVer` separately. Each
accepts `newest-within-branch` or `float-to-newest`. Stable authored
floats start on the same major. Within-branch pre-1.0 selection uses the
same major and minor. An opaque branch uses the identical label.
Pre-1.0, opaque-label and tie choices require an explicit admin setting.
Numeric graph versions follow `versionRank`, including equivalent
spellings such as 1 and 1.0.0. If opaque or unversioned items participate
in newest selection, chronology orders the whole set. `tie` chooses
`ascii`, `ranked` or `recent`, ending in ascending ASCII binding and target
IDs. None of these choices changes a recorded result.

## Confirmation and replay

The host independently pins `key(issuer,scope)` as a lowercase hex
Ed25519 public key. Its `signer()` signs the ranked default and final
resolution with the corresponding server key. The ledger records the
named policy, exact selection, binding, input proofs, provenance
commitments, reason, and the ranking's determinism mode and state.
The policy, ranking snapshot, signer pins, record lifetimes, prior head
and eligibility must remain current through the final SQLite commit.

`privileged(request)` supplies an approved exact artifact or null.
Changing or floating a privileged artifact requires an independent
positive `approved(oldHash,newHash,request,binding)` decision.
A confirmation click cannot authorize privileged code.

The host's `requireConfirmation(request)`, a signed app opt-in or a
request opt-in can each require a prompt. Compare against the latest
ledger for this exact scope. Without a prior run use the authored choice
or ranked baseline. A stale supplied previous ID fails. The host renders
`confirm({name,context,previous,target,rule,reason})` outside the guest
surface. Only explicit acceptance permits the proposed change. A refusal,
concurrent choice or changed approval leaves the old ledger intact.

Each fresh resolution creates a new signed ledger ID and links the prior
one. Device and server overrides and replacements mark altered play.
Count hard filters, the rules supporting the winning vote and positive
preferences on its winning score, even when an app pin chose the same
bytes. A zero weight or losing preference does not count. Replay and score
checks use the signed proposals from that run, including for older ledgers
where the primary rule alone determined the stored flag.
Keep these manifests separate from the default board. A normal authorized
rebind can change a fresh answer without invalidating a previous one.

`replay(id, purpose)` verifies the archived receipt by immutable ID and
the offline key pin `historical(key,issued,id)`. It reads only the local
inventory via `local(target,id,purpose)`, without live name, key, ranking,
policy or network lookups. That callback must authenticate the reader
and authorize the private receipt. Missing records report a gap. A
missing object or quarantine permits transcript inspection only. A
retracted object is visibly flagged and can run locally only when held,
eligible and safe. The `check` purpose additionally requires authoritative
material. Publication always requires a separate explicit host verdict
covering #32445 build, validator, evidence and board checks and is always
blocked for retracted material.

For the private player surface, stored replay association and score checks,
see [Confirming a changed dependency in a private player](private-resolution-play.md).
