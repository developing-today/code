# Private Explorer revision view

`mountForkView(root, host)` from `src/graph-fork-view.mjs` installs a
reader-scoped panel. Await `open(graphId)` on the returned controller to
inspect an authorized object. A missing or inaccessible object gives the
same unavailable message. Call `close()` or abort the host's session
signal when the reader or account changes. The panel discards its
history, choices and in-flight display updates. No public route, catalog
mutation capability or signer is installed in a guest.

## Reader workflow

Open a parent or child in **Lineage** to move between exact revisions.
The provenance panel includes the object evidence, signed operation,
actor, namespace, ownership era, authorization, input evidence and any
current or historical bindings. Related posts have their own signed link
evidence. A search for similar content compares visible line sequences
and orders compatible matches by shared lines. It creates no links,
lineage, ownership or custody evidence.

Compare a child to its parent, or select two children for a merge review.
The review preserves the exact base, left and right IDs. Inspect both
deltas against the parent or the sibling-to-sibling comparison. A line
diff labels insertions and removals with revision-specific line numbers
and distinguishes line endings from end of file. Unknown, binary,
incompatible and oversized inputs report unavailable comparisons.

For later edits, open the common ancestor and choose two different
children. **Advance left** and **Advance right** replace that side's choices
with the visible children of its selected revision. Select the desired
child at each step. **Undo left** or **Undo right** returns one level
without moving the other side. The original base stays fixed. Each side
can follow eight signed edges, with up to 32 children per advance.
A wider or deeper branch requires a narrower starting point. Related
posts and similar matches never enter these lists.

Changing either side clears the review. A review or publication reopens
both paths under the current reader's permissions. If a path has changed
or access is withdrawn, the panel clears the old content. **Reload
branches** checks access again. Pin and follow still apply only to the
base's direct children.

Each conflict displays its immutable ID, zero-based half-open base range
and all three source regions. Select a side, restore the base or enter
custom text. **Preview resolved merge** remains disabled until every
conflict has a choice. Publication requires a fresh host preview with no
remaining conflict and a verified output descriptor distinct from all
three inputs. Document heads use the catalog's document merge adapter.
For a private first divergence, the host calls
`graphDocumentBranches(load, "private")` from
`pkgs/id/web/src/collab-graph-fork.ts`. Pass its `documentRevision` and
`documentMerge` to catalog trust. The synchronous loader resolves a
fresh, authenticated native projection for the current actor. Register
`read(actor).base` as the original and commit the two verified children.
For an existing catalog with prior merged checkpoints, supply the exact
stored object mapping to `graphDocumentMerge(resolve)` and a corresponding
native checkpoint verifier for each update. Resolve
the authenticated actor's exact three IDs against the registered note
pins and `DocumentLog::verified_divergence`. Convert each verified frame
to a Uint8Array. Recheck the mapping on each call. A document preview
shows step types, operation IDs, offsets, original step JSON and ranges
in the common checkpoint. Choose left or right on overlaps. An
untransformable step requires an edit to its branch before publication.
The line editor cannot rewrite their contents. A missing adapter cannot
produce a publishable preview.

**Create update** and **Create fork** show an exact diff before publication.
Editing again invalidates that review. The new file's source is the graph
ID of `{schema: "id.fork.edit/v1", parent, operation}`. Reverting to an
ancestor's bytes or matching another branch's edit keeps the exact
parent in the new revision. Its signed parent edge leads back to the
original sources. The default intent is a personal edit. Nomination is
an explicit checkbox only for public outputs.
A merge takes the most restrictive input classification. Neither action
moves an existing binding. The catalog rechecks authorization and
recomputes the merge proof during the signed commit.

An exact pin stores one chosen child. Following a ranking asks the host
for a fresh eligible nomination. The view shows the previous and current
choices separately from the pin, with the rule, policy, weight version,
winning binding and ledger ID in decision evidence. Selecting a new
winner leaves the pin and recorded decisions intact. Even after 32 or
more intervening choices, refresh restores the current pin and ranked
winner independently. A withdrawn choice stays hidden until access
returns. Explorer never promotes an earlier choice to replace it.

Use **Review decisions** to inspect an earlier outcome for this parent.
Choose a recent receipt or paste the full **Decision ledger ID** from
a saved choice, including one older than the last 32 entries. **Replay
decision** verifies the signed receipt and shows the original selection
rule, exact revision and child proof. Ranked decisions also show their
policy, weight version, winning binding and determinism mode. **Open
recorded child** checks access and the recorded edge again. Use **Back**
to return to the parent. Reviewing history leaves the current pin and
ranked choice unchanged and makes no new ranking request.

For an owner-authored private document merge, a host can offer
**Prepare signed decision** on the catalog result. The host implements
`prepareDocument(target, expected)` by calling
`forks.documentDecision(target, expected, actor)` under its authenticated
session. Persist the returned record privately and return just its ID
after the write. The panel shows that ID to the owner. This step rechecks
the actor, namespace, input proofs, exact step decisions and output. It
never signs a note, changes a namespace binding or supplies a trusted
verification key. The note owner must check the decision independently.
For the local signed save and later replay use the
[owner-device instructions](../../id/book/reference/cli-graph.md#confirm-an-explorer-decision-on-the-owner-device).
Only send the signed record on stdin. Supply trusted authorizations and
keys from the host, independently of the record.

## Trusted host callbacks

Bind each operation to the authenticated reader before mounting the
panel. The host retains signing keys and independently checks access at
commit. Only data enters the DOM.

Create one `forkSelection(authority, forks, trust, actor, query)` per
authenticated session and pass its `query`, `resolve`, `remember` and
`currentChoices` members to the panel. The host checks `trust.active(actor)`
against the session and retains the catalog and journal on its side of
the boundary. To replay a decision, call `replay(ledger)` on the journal.
It verifies the private receipt and exact child revision, rechecks read
access and returns the original trace without consulting live rankings.
An owner host can optionally supply `replayChoice(parent, ledger)` from
the same session's journal to the panel. This also restricts the lookup
to the selected parent and returns the verified child proof. Keep the
unscoped `replay(ledger)` on the trusted side of the bridge.
The journal's `choices(parent)` history returns accessible decisions
from the last 32 entries in chronological order. Hosts should pass
`currentChoices(parent)` to restore the panel. It checks at most three
receipts and refuses a snapshot superseded during verification.

| Host member                       | Contract                                                                                                                                                                                        |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `view(id)`                        | Return `GraphForks.view(id, reader)` with file bytes as a Uint8Array.                                                                                                                           |
| `similar(id)`                     | Optional. Return a bounded list of already-scoped candidate IDs. Each object's bytes are read and checked again before comparison.                                                              |
| `preview(input)`                  | Call `GraphForks.preview(input, reader)` for the exact base, left, right and resolutions. Document merge adapters use the same conflict and proof contract.                                     |
| `commit({operation,data,output})` | Check publication intent, bind the actor and current namespace era, sign a fresh control command and await `GraphForks.commit(signed, output)`. Return the signed catalog record.               |
| `query`                           | A typed global query for the ranked follow action.                                                                                                                                              |
| `resolve(parent, options)`        | Offer an exact child pin or the result of the session's typed query through the journal.                                                                                                        |
| `remember(record)`                | Revalidate and retain the latest offered decision with fields in order `{parent,target,rule,trace}`. Return the immutable ledger graph ID. An invalid response never marks the selection saved. |
| `currentChoices(parent)`          | Return `{pin, ranked, previous}` with the latest pin, latest ranked choice and immediately preceding ranked choice. Missing or inaccessible entries are null.                                   |
| `choices(parent)`                 | Optional. Return visible decisions from the most recent 32 entries for this parent, oldest first.                                                                                               |
| `replayChoice(parent, ledger)`    | Optional. Verify the exact receipt under this session and parent, including the signed child revision.                                                                                          |
| `signal`                          | Optional session AbortSignal.                                                                                                                                                                   |

## Browser evidence

Run `node test/fork-view-browser.mjs` under Fleet with `CHROME_BIN` set to
the available Chromium executable. Playwright serves only a disposable
test page and the local module allowlist. The test connects Chromium to
an isolated SQLite catalog with temporary signing identities. It exercises
the signed sibling branches, ranking selection, evidence and publication
controls at desktop and touch widths. It reopens the signed journal,
replays the earlier ranked choice after the winner changes, verifies
that replay makes no ranking calls and checks inactive-session refusal.
It also refreshes after 32 ranked choices and verifies that withdrawing
access to the latest pin and winner keeps older choices out of the panel.

For the signed document scenario, also build the isolated synthetic
projection in `pkgs/id/web` on Fleet and launch the Explorer test with
`ID_GRAPH_DOCUMENT_FORK=1`. It exercises the real merge adapter, catalog
signatures and Chromium review. The private host separately seals the
resulting note.

```sh
bun build src/test-fixtures/document-fork.ts --target=node --outfile=dist/graph-fork-fixture.mjs
cd ../../id-explorer
ID_GRAPH_DOCUMENT_FORK=1 node test/fork-view-browser.mjs
```
