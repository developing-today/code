# Graph forks in the Explorer catalog

`new GraphForks(authority, trust)` runs inside the authenticated host.
It stores immutable revisions and signed edges in the account catalog.
No operation moves a namespace binding. A publishing host must still
obtain a separate authorized binding for the new graph ID.

## Commit a relationship

Use the existing `signControl` actor signature over
`id.namespace.control/v1`. Provide the current namespace ID and era,
actor account, millisecond time, fresh UUIDv4 nonce, operation and
exact data. Submit the signed command to `await forks.commit(signed,
{ file, bytes })` with the new graph descriptor and Uint8Array. Original
objects come from the verified object store. New revisions must have
fresh graph IDs. Descriptor, length and byte hash must all agree.

| Operation        | Signed data                                                                                                                          |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| `fork`, `update` | `target`, one-element `parents`, `base` equal to that parent, `classification`, `nominated`                                          |
| `merge`          | The same fields with ordered left and right `parents`, their shared `base`, explicit `resolutions` and the merge engine's `proof` ID |
| `related`        | Existing `source`, `target` and `classification`. Omit the second argument to commit.                                                |

Classification may remain the same or become more restrictive than
each input and the issuing namespace. Only public revisions may be
nominated. A public personal edit remains readable without entering
the ranked candidates. Related posts appear in both directions.
Neither their presence nor a similarity score establishes ancestry.

The catalog checks the signed command, current actor, namespace,
authorization, original receipts and exact inputs. It rechecks the
scope in the transaction that appends the output blocks, relationships
and record. Duplicate actor nonces and existing targets are refused.
Each record contains `id`, `signed`, `receipt` and `evidence`. The home
countersigns commitments to the actor command and to the scoped
authorization, exact input proof IDs and optional document descriptor.
Use `await verifyFork(record, trustedHome)` to verify attribution. The
trusted home is pinned independently of the record. Historical receipts
cannot authorize further publication.

## Compare, merge and follow

`await forks.view(id, reader)` returns the verified object, its signed
revision if present, parent IDs, direct child records, related records
and authorized current and older bindings. The host may compare the
returned objects using `compareRevisions`. Unsupported comparisons
stay unavailable. Similarity groups remain a separate review aid.

Call `await forks.preview({ base, left, right, resolutions }, actor)`
with exact IDs. The base must be reachable along recorded parent
edges from both heads. Show the base, both sides and unresolved ranges
before committing. A conflict leaves the output null. A resolved plan
returns an engine proof and a new object. The catalog recomputes the
plan from the signed inputs and checks its proof and result at commit.

For text, use `mergeRevisions` as the synchronous `merge` adapter.
Resolutions carry a conflict ID, a choice of left, right, base or edit,
and text for an edit. Document heads must have the same descriptor.
Recording a document fork or update requires a synchronous
`trust.documentRevision({ base, output, operation, classification }, actor)`
check against the authenticated parent and child. A signed catalog command
with arbitrary bytes cannot substitute for a signed document revision.
Merges use only the trusted `documentMerge` adapter provided by #32509.
That adapter verifies the step history, transforms and changelog proof
and exposes unresolved step ranges. If it is absent the operation
fails closed. The catalog never substitutes a line merge for a document.

`await forks.resolve(parent, reader, { pin: childId })` selects an
authorized direct child exactly. A missing pin cannot fall through.
Use `{ query }` to follow the policy-ranked child. The result identifies
the target, signed revision, rule and trace. Save the exact target and
trace for replay. Following a new winner leaves the old pin intact.

## Current review marks

The private revision explorer projects local decisions at read time.
An object annotation appears beside its evidence. Binding, name and
namespace decisions appear on the corresponding authorized binding.
Refresh to obtain the current projection. A report does not change a
receipt, block a read or alter ranking. A suspended object or byte hash
is unavailable from this server. A restricted name or binding can still
appear in the authorized history and cannot win a floating resolution.
A permitted pin to the object remains independent.

For signed upload and custody evidence, supply the local account catalog
as `policy.takedowns = new TakedownPolicy(authority)` on the trusted
reader. `reviewObservations` projects marks only for a verified and
visible object and byte hash. `releaseBindingEvidence` uses the local
`releaseNames` resolver's catalog and the exact signed namespace,
binding, target and path. Both readers omit the `takedowns` field
when there is no current mark. Do not retain the projection as signed
evidence or reuse it to authorize another operation.

## Trusted host inputs

- `key(actor)` supplies the active Ed25519 key. `ceiling(reader)` and
  `canRead(id, reader)` check classification and current authorization.
  `object(id, reader)` returns a verified original with file, bytes,
  classification, proof ID and optional document ID. Staged output
  bytes enter only through commit.
- `authorize(event)` returns the verified graph ID of the authorization
  for this exact operation, including input rights, author, target,
  disclosure and any nomination gates. For a non-owner,
  `scope(event, owner, authorization)` must additionally confirm live
  membership or delegated scope. These callbacks are synchronous.
- `bindings(id, reader)` returns verified, reader-scoped rows with
  namespace, path, binding ID, version string, target and current flag.
  `rank(query, reader, nominations)` runs the trusted namespace search
  over those eligible children. It must enforce current publication,
  executable closure and retraction checks. The catalog rechecks
  membership, `policy(reader)`, optional `weights(reader, kind)` and the
  winning binding after the asynchronous ranking call.

## Private authenticated revision browser

Use `privateGraphBrowser` from `src/private-graph-browser.mjs` on an
opted-in private worker. Construct it once per account catalog instance
using the existing `PublisherAccounts`, a trusted HTTPS origin, and the
host's trusted catalog projections. Bind its `fetch` method only at the
same-origin private path `/private/graph-browser`. This module does not
register any route with the public worker.

The host provides the [typed lookup](namespace-search.md) trust inputs,
including the pinned federation on that account authority, the real
publication index and either a verified evidence lookup or an asynchronous
evidence provider. It also provides the existing `GraphForks` readers
`object`, `canRead` and `bindings`. They must check the authenticated
reader, visibility, active policy, retention and custody independently.
Only supply bytes permitted for delivery. Require the exact signed
binding among the visible reverse names at the selected path. Never take
these projections, enrollment choices or a reader ID from the request.

In the private account page, import `mountGraphBrowser` from
`src/graph-browser.mjs`. Pass an abort signal tied to the current login
and abort it on sign-out, account change or navigation. The form accepts
a namespace spelling or ID, a path and optional kind and signature. An
existing selection can also open an exact historical pin.

```js
const browser = mountGraphBrowser(panel, { signal });
await browser.open(reference, { name: path, kind }, { binding, target });
```

**Pin this binding** reopens the displayed name's exact binding and target
for the current lookup. **Open current binding** checks the same original
namespace, home and typed query even if the form has been edited. Inspect
the binding details to compare IDs, then choose **Reopen pinned binding**
to return to the earlier revision. A new lookup, refusal, expiry or sign-out
clears this temporary selection. The panel stores no persistent preference
and cannot change a name.

Opening a name verifies the publication and records an opaque view for
this account session. Every read rechecks the same home, proof, policy,
binding, target and permissions. Only the root and neighbors revealed by
verified reads are navigable. A moved binding invalidates an unpinned
view. A historical pin still requires current access. Restart, expiration
or lost authorization requires reopening. The browser clears stale content
on refusal, abort or local timeout. A five-minute view is not a grant.

**Find similar** checks up to six distinct visible neighbors in order
of parents, children and explicit related posts. It reads each through
the same private view, checking the source and selected edges before
and after the scan. It never enumerates the catalog. The percentage
counts each shared line twice and divides by the combined line count,
including line endings in the comparison. Binary, document and
incompatible revisions stay unscored. Overlap cannot establish ancestry.

The reader supports comparing and navigating signed branches and related
posts. Its HTTP handler cannot sign or publish. It accepts up to 8 KiB per
request, 32 incident edges and 8 MiB of files per branch inspection,
1 MiB for the displayed object, 256 discovered IDs per view, and 3 MiB
per encoded revision response. Larger histories require a narrower view.
The host must independently bound its evidence queries and account for
storage and delivery costs. A small catalog keeps at most 64 views.

Run `ID_GRAPH_BROWSER=1 npm run test:namespace-claims` with Chromium
installed to exercise two private signed-in workerd homes, a qualified
lookup, sibling comparison, account isolation and withdrawal after a
SQLite restart. Sample files and the signing clients stay in the tests.

### Optional owner actions

To use the [fork view host](graph-fork-view.md#trusted-host-callbacks)
inside this browser, opt in at both ends. By default the browser offers
reading and temporary binding pins only.

1. Supply a synchronous `allowOwner(actor, scope)` to
   `privateGraphBrowser`. Return true only for an active owner workflow
   under current host policy. A direct session must own the local root
   in the same era as the selected current binding. Frozen roots, mirrors,
   other readers and exact binding pins stay read-only.
2. Pass `{ signal, owner }` to `mountGraphBrowser`. Tie the signal to the
   login. The optional `owner(scope)` factory receives the opaque view
   token, namespace, home, era, binding, target, policy, opening query
   and a signal for this view. Return null for a reader. Otherwise return
   the session's existing fork callbacks through the trusted host bridge.
   Supply `commit` and optionally `preview` for publication. Supply
   `resolve`, `remember`, `currentChoices` and the host's fixed global
   `query` for durable child pins and ranked follow. The binding lookup
   and the typed query for nominated children can use different names.
   Pass the session journal's `replayChoice(parent, ledger)` to inspect a
   signed historical receipt, and `choices(parent)` to list recent ones.
   These callbacks use the same private bridge and current access checks.
3. On the trusted side of that bridge call
   `await browser.ownerScope(request, view)` for each operation. Pass the
   current authenticated same-origin JSON POST and opaque view token.
   This internal method reopens the exact binding, verifies visibility
   and policy, and derives the actor from the original direct session.
   Never use a browser-supplied actor or treat the scope as a grant.
   Independently validate the exact operation, every input, classification
   and nomination. Keep signing keys and the choice journal on the host.
   Recheck current permissions and session at the write boundary.

The built-in private dispatcher implements step 3. Supply `ownerActions`
alongside `allowOwner` on the server and use
`owner: privateOwnerBridge({ call, query, publish, documents })` from
`src/graph-browser.mjs` on the client. The authenticated transport passes
`call(packet, signal)` to `browser.ownerAction(request)` as a same-origin
JSON POST containing the packet. Forward cancellation. No HTTP write
route is registered. The packet contains only `view`, `operation` and
`value`. The bridge accepts up to 5 MiB of JSON for byte arrays and
up to 1 MiB of revision bytes, matching the reader's object limit.

Configure the trusted host with these members of `ownerActions`.

- `query(scope)` selects the fixed query for this view's choice journal.
- `authorize(scope, operation, value)` must synchronously approve the
  exact inputs and publication intent. It can be called repeatedly,
  including inside the final write transaction. Never infer approval
  from a view token or the presence of an enabled button.
- When `publish` is enabled, `sign(scope, event)` returns the signed,
  unchanged control command after owner approval. The catalog checks
  the parent proofs and merge result before signing and at commit.
- When `documents` is enabled, `persistDecision(scope, record, verify)`
  calls `verify()` at the private write boundary and returns the saved
  record ID. The transport never receives a document signer.

A committed child becomes navigable only after the catalog supplies its
signed parent edge. Publishing leaves the selected binding untouched.
For private documents, `prepareDocument` can persist a verified catalog
decision for separate owner review. It must never sign the owner's note.
A later withdrawal or a change of session invalidates the current view.
After interruption inspect the signed history before retrying a write.

Run `node test/fork-view-browser.mjs` with Chromium available and
`ID_GRAPH_DOCUMENT_FORK` unset to exercise the owner mount against a
disposable catalog. The test checks account isolation, private pins,
ranked follow, a signed update and permission withdrawal.
