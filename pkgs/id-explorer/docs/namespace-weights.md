# Ranking policy and published weights

Configure the private catalog with `new NamespaceWeights(authority,
{ operator, userKey })`. The operator is an independently pinned Ed25519
public key in lowercase hex. The account service supplies the current
key for each authenticated reader. Do not take keys or identity from
an app or a search request.

## Setting policy

The operator or reader signs an update with `signWeights(privateKey,
{operator, actor, kind, previous, values})`. The actor is the literal
`operator` or the account ID. The kind is null for generic overrides.
Set previous to null on first use, then use the graph ID from the last
successful `await catalog.commit(signed)` for that actor and kind.
A new record replaces the override map for that scope. An empty map
resets that layer. Concurrent proposals cannot both succeed.

Weights are signed integers from −1,000,000 to 1,000,000. The host
computes initial weights for the kind, then overlays generic operator,
kind-specific operator, generic reader and kind-specific reader settings,
in that order. Code favors delegated authority, text emphasizes links
and data emphasizes independent use. Penalties have negative weights.
Unknown measurements contribute zero and retain a null value in the trace.

## Publication and lookup

Call `await catalog.prepare(reader, kind)` before a search and pass the
returned function as the search host's synchronous `weights` callback.
It checks the caller, kind, current policies, public vector and key pins
on every use. A stale snapshot requires a new search. Preparation verifies
the signed records before it publishes the exact effective vector.
An anonymous reader uses null. An explicitly selected namespace bypasses
ranking.

The public lookup handler `catalog.response(version)` accepts only
the content ID carried by the resolution trace. The returned document
contains schema, kind and numeric values. An independent verifier can
recompute the graph ID with `graphRecord(document).id`. The public object
has no user ID, signer, preference history, friends, query or target.
A rare combination of custom weights can still be recognizable to someone
who already knows it. Keep personalized resolution traces private.

The public Launchpad Worker advertises `rankingWeights` in
`/.well-known/id-graph`. Append the exact `trace.weights` graph ID
to that URL, preserving its slash. For example, request
`GET /try/graph/weights/content/raw-blake3-256.<64 lowercase hex digits>`.
`HEAD` checks availability. The catalog serves only immutable vectors
already published by `prepare`. No login is required. A missing version
returns 404 and a failed integrity check returns 503. No query selector
can choose a reader, enumerate policies or initiate a search.

Validate the returned document with `graphRecord(document).id` against
the exact trace version. A historical vector explains the recorded
decision. It does not report the latest settings or grant access to
the underlying objects. Test locally with
`node --test test/namespace-weight-route.test.mjs`.

## Ranked search in the private browser

On a private account host, supply `ranking: { operator, userKey, allow }`
to `privateGraphBrowser`. Use the same operator pin and account key reader
as the signing catalog. The public lookup must serve the same catalog.
Set `trust.socialOrigin` to the private HTTPS origin and supply the
[session permissions and evidence](namespace-search.md). A synchronous
`allow(reader, query)` must approve the name, kind and disclosure of the
effective vector for this session. Limit publication to supported kinds.
The host checks permission before publication and again during resolution.

For exact local paths the host can set `trust.index` to
`localNameIndex(authority, discover)` from `src/namespace-search.mjs`.
Return all permitted namespace IDs for this lookup from
`discover(query, reader)`. The existing binding index supplies the current
signed head or the specified historical binding. The resolver checks the
type, target, classification and full evidence. Hosts with aliases or
mirrors must also supply the verified mappings and foreign records
described in the search guide. Never truncate the permitted set.

On the private page, call `mountGraphBrowser(panel, { signal, weightsOrigin })`.
Use the login's abort signal and pin the public HTTPS origin independently
of search results. Leave Namespace empty to request a ranked search.
Entering a namespace still opens it directly. Without the optional server
and page settings the browser retains its original explicit lookup.

The same-origin POST body is `{ method: "search", query: { name, kind, signature } }`.
Only name is required. A reader, pin, namespace, policy or weight selector
is refused. The private response includes the decision and its display
lifetime. On logout or account switch, abort the signal to clear the view.

The browser calls `verifyRanking(weightsOrigin, query, decision, { signal })`
from `src/namespace-ranking-reader.mjs`. It reads the exact graph ID
without credentials, redirects or a referrer. It checks the canonical
document, requested kind, signal weights, contributions, totals, ordering,
ties and winner before showing results. Opening a ranked revision pins
the exact binding and target and requires independent read authorization.
A server selection takes precedence and has no weighted score.
Verification confirms the arithmetic of the reported measurements.
Only the private host can establish eligibility, relationships and custody.

An independent reader with just the origin, version and requested kind
can call `fetchPublishedWeights(origin, version, kind)`. Use null for a
generic request. A version can be recognizable, so only contact the
trusted public host. Never send the private trace to that endpoint.

## Federation

For a spelling collision, collect eligible local and foreign facts for
the authenticated reader. Use `rankClaims` in the synchronous federation
rank callback and return its `ordered` permutation. The target is the
namespace genesis, not a release. The binding is the local receipt or
foreign registration. The current registration and era must still match.
A stale set fails rather than dropping an inconvenient candidate. Resolving
objects inside that namespace requires separate binding and dependency
checks.
