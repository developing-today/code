# Design: the reader's searchable-corpus boundary in the Alice/Bea/Cy board-post fixture (#22922)

- **Issue:** [#22922](https://github.com/developing-today/code/issues/22922), inventory IDEA-0093 and IDEA-0094
- **Story:** #20788. Related: #22148 (closed, defined the searchable corpus), #22149 (the whole end-to-end proof),
  #18437, #20785.
- **Sources:** [`implementation-plan.md`](../../pkgs/id/book/research/implementation-plan.md) ("One end-to-end proof"),
  [`research-discovery-search.md`](../../pkgs/id/book/research/research-discovery-search.md)
- **Builds on:**
  [the #22148 record](../2026-12-16T20-53-00Z_design_id22148_searchable_corpus/2026-12-16T20-53-00Z_design_id22148_searchable_corpus.md)
  and the shared contract in [`id-core/src/discovery_search.rs`](../../pkgs/id/crates/id-core/src/discovery_search.rs).
- **Status:** decision record with an executable fixture for the search boundary.

## Intent

The research plan gives one fixture for the whole programme: a board post with a pinned sketch and an editable note.
Alice authors both. Bea may edit the note and view the sketch. Cy may read the note alone. A local node and an
independently hosted node receive the same signed inputs, policy and causal cut, and must agree.

#22148 said what a reader's searchable corpus is. This record places that boundary inside the fixture. It says, for each
of the plan's five steps, what search may show each reader, which check enforces it, and which part of the step belongs
to another component. The fixture's search half is now a test,
[`id-core/tests/board_post_search_boundary.rs`](../../pkgs/id/crates/id-core/tests/board_post_search_boundary.rs).

## The boundary

A reader's searchable corpus at policy epoch _e_ is the set of current source revisions in that reader's
`allowed_revisions` at _e_. Four rules follow, and the fixture checks each one.

1. **Filter before ranking.** Rows outside the scope never score, never count towards the page limit and never change
   the order of visible rows. In the fixture the sketch matches more query terms than the note, and Cy still gets the
   note on a one-row page.
2. **An edge needs both grants.** A link is shown only when the reader holds the edge and its target revision. Cy is
   given every edge id in the fixture and still sees no link from the note to the sketch, because showing it would
   reveal that a hidden sketch exists.
3. **Every result carries its authority.** A hit names its reader, policy epoch and corpus generation. Opening it
   rechecks all three against the current state before any text is returned. A hit minted for one reader never opens for
   another.
4. **Sending is narrower than reading.** Text goes to a hosted model only under a grant bound to the same reader, epoch
   and provider, all or nothing. A grant from an older epoch sends nothing.

Both nodes run the same `search_local_exact` over their own copy of the rows. Parity means equal `SearchResponse` values
for every reader, whatever order the rows arrived in and even when an adapter repeats a row.

## The fixture, step by step

| Step                                                 | Search-side expectation                                                                                                                                                                               | Check                                       | Owned elsewhere                                                                   |
| ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------- | --------------------------------------------------------------------------------- |
| 1. Alice publishes offline, then the node restarts   | Each reader gets the same answer before and after restart, and from the hosted node                                                                                                                   | equal responses                             | signed identity, causal-cut capture, offline backstop (#22149)                    |
| 2. Bea edits offline, Alice revises, a merge follows | Cy sees only the note and no sketch edge. Search shows one hit per source, chosen by score then revision id. A pre-merge hit fails with `GenerationChanged`, and a retired branch head with `Retired` | `search_local_exact`, `open_exact_revision` | branch display and merge provenance belong to the note's history view, not search |
| 3. Bea's media read is revoked while she is offline  | Opening an old sketch hit fails with `PolicyChanged`. New searches neither rank the sketch nor show the pin edge. An old-epoch model grant fails with `WrongEpoch`                                    | policy epoch on hits and grants             | the copy already on Bea's device, receipts for earlier reads                      |
| 4. A guest effect's reply is lost                    | A lost answer is `Unavailable`, never an empty `Ready`, and its hits cannot be opened                                                                                                                 | `unavailable_response`                      | counting the one external effect, reading the prior result (guest effect ledger)  |
| 5. The projection is discarded and rebuilt           | Same generation, same eligible set, same order, and every rebuilt hit opens against the source rows                                                                                                   | equal responses, `open_exact_revision`      | real index rebuild timing and Atlas adapters                                      |

### Decisions taken here

- **Branches are not search results.** Two current heads of one note give one hit, picked by score and then by stable
  revision order. The plan's "each entitled reader sees the appropriate branches" is a history-view promise. Search
  answers "which sources match", and the history view answers "which revisions exist".
- **Revocation is a new epoch, never an edit of the old one.** The fixture revokes Bea by moving her to epoch 2 without
  the sketch. Every older hit and grant becomes unusable at once, without a list of what to recall.
- **Unavailable is its own state.** A hosted node that lost a reply reports `Unavailable`. A caller must never treat it
  as "no matches", or a lost reply would look like an empty board.

## Acceptance

- The new test passes in CI with the rest of `id-core`.
- #22149 can reuse the same names (`post:board-1`, `note:board-1`, `sketch:board-1`; readers `alice`, `bea`, `cy`) and
  the same five steps when it adds the publish, merge, revocation and effect checks across real nodes.

## Not decided here

- How the hosted node signs or transports rows. The sync bridge record for #22862 covers that.
- Ranking beyond the exact local reference path. Atlas hybrid ranking still has to meet rules 1 to 3.
- How the history view presents branches to Cy, who can read every note revision.
