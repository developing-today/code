# Design: what counts as a reader's searchable corpus (#22148, IDEA-0093)

- **Issue:** [#22148](https://github.com/developing-today/code/issues/22148), inventory IDEA-0093
- **Source:** [`research-discovery-search.md`](../../pkgs/id/book/research/research-discovery-search.md)
- **Builds on:** the reader-scoped search contract in
  [`id-core/src/discovery_search.rs`](../../pkgs/id/crates/id-core/src/discovery_search.rs) (#21851), the
  derived-visibility policy record
  [`2026-11-26T13-00-00Z_design_derived_visibility_profiles_13583`](../2026-11-26T13-00-00Z_design_derived_visibility_profiles_13583/note.md),
  and the local-only provider decision in
  [`2026-12-04_design_id6381_provider-disclosure.md`](../2026-12-04_design_id6381_provider-disclosure.md).

## Intent

The research note says a reader's searchable corpus is not one set. Three different propositions get mixed up when one
index answers every question:

1. **Object authority.** The reader may search and open the text of an exact source revision.
2. **Edge authority.** The reader may learn that a published assertion (an edge) exists between two objects, with its
   provenance.
3. **Model-egress authority.** The text of a revision may be placed in a request to a hosted model service, for this
   reader, under this policy, to this named provider.

This record fixes how the three relate, which one each ID surface consults, and how the relation is tested. It does not
choose a ranking engine or a model provider.

## Decision

### The searchable corpus is the object set, and only the object set

A reader's searchable corpus at policy epoch _e_ is the set of **current source revisions** in the reader's
`allowed_revisions` at _e_. Nothing else contributes text, terms, vectors or statistics to a strict-profile ranking.

- An edge never makes its endpoint searchable. Edge authority answers "may I see this link", not "may I see what it
  points to". A permitted edge whose target is not in the object set is not shown either, because showing it would
  reveal that the hidden target exists.
- An object never makes its edges visible. A readable note does not reveal its restricted outgoing assertions.
- A result from lexical or vector retrieval is explained only by that branch. Graph expansion is a separately labelled
  phase and never explains why a hit matched, and no inferred shortcut through a hidden object is emitted.

This is what `search_local_exact` already does: it filters by `allowed_revisions` before scoring, and keeps
`permitted_links` only where both `allowed_edges` holds the edge and `allowed_revisions` holds the target.

### Model egress is a third, narrower grant

Permission to read is not permission to send. A revision's text may enter a hosted model request only when **all** of
these hold at the moment the request is built:

- the revision is in the reader's current object set (egress never widens reading);
- the revision is named in a **hosted-model grant** bound to the same reader, the same policy epoch and one named
  provider;
- the result that names it came from a search under that same reader, epoch and corpus generation, and the revision is
  still current (the same checks `open_exact_revision` makes);
- the total text fits the grant's byte budget.

The check is all-or-nothing. If any selected revision fails, nothing is sent and the caller gets the reason. There is no
silent dropping of a revision and no truncation, so the model never answers over a context the user did not see
approved. Edges and their provenance are never placed in the model context; only the granted revisions' text is.

A grant is not derived from any other right. A read grant, a world capability, a disclosure acknowledgement for a file
read, or an earlier grant for another provider does not count. The local-only Ollama route chosen in #6381 remains the
only approved route for that feature; this record defines the gate a hosted route would have to pass, it does not
approve one.

### Which surface consults which proposition

| Surface                                     | Object set | Edge set              | Egress grant |
| ------------------------------------------- | ---------- | --------------------- | ------------ |
| Lexical / vector / fused ranking            | Yes        | No                    | No           |
| One-hop expansion of a hit                  | Target     | Yes                   | No           |
| Open exact revision                         | Yes        | No                    | No           |
| Graph viewer (nodes, degrees, layout)       | Yes        | Yes                   | No           |
| Hosted model request (summary, answer, tag) | Yes        | No (never in context) | Yes          |
| Query text and query embedding sent out     | n/a        | n/a                   | Yes          |

The last row matters: a private query string is itself content. Sending it to a hosted embedder needs the same
provider-bound grant as sending a revision.

### Ranking statistics

The strict profile of the derived-visibility record applies unchanged: ID ranking over the object set uses statistics
computed only over that set (exact local scan, or a physically separated index per visibility scope). The monolithic
Atlas FTS index keeps its declared looser contract on order; membership and count stay strict. A surface that advertises
the strict profile must not be served from the monolith.

## Implementation slice in this change

Add to `discovery_search.rs`:

- `HostedModelGrant { reader_id, policy_epoch, provider, revisions, max_text_bytes }`, a separate record rather than a
  field on `ReaderScope`, so read scopes stay unchanged on the wire and an egress grant can only be added explicitly.
- `hosted_model_context(response, hits, current_reader, current_generation, grant, corpus)`, which rechecks every hit
  with `open_exact_revision`, then applies the egress rules above and returns
  `HostedModelContext { provider, reader_id, policy_epoch, generation, entries }` with only
  `(source, provenance_id, text)` per entry.
- `EgressError`, naming the failed rule (`Open`, `WrongReader`, `WrongEpoch`, `WrongProvider`, `NotGranted`,
  `OverBudget`, `Empty`).

No caller sends anything yet; this is the gate the first hosted route must call.

## Verified when

Unit tests in `discovery_search.rs`, run remotely with `cargo test -p id-core --lib discovery_search`:

1. A revision the reader may open but that is not in the egress grant is refused with `NotGranted`, and nothing is
   returned for the other selected hits.
2. An egress grant naming a revision the reader cannot read is refused (the open check fails first), so a grant never
   widens reading.
3. A permitted edge's target text is not in the context unless the target is itself selected and granted, and no edge or
   provenance of an edge appears in the context.
4. A grant for another reader, another epoch or another provider is refused.
5. A context over the byte budget is refused whole, not truncated.
6. The happy path returns exactly the selected texts, in hit order, with their provenance.
7. The existing tests for filter-before-rank, edge separation and hidden-only mutations still pass.

## Out of scope

- Choosing a hosted provider, a retention policy or a key-custody route.
- Wiring the grant into a UI or the native shell. A consent screen must show the provider, the revisions and the byte
  count before a grant is minted.
- Per-scope physical indexes for Atlas; the derived-visibility record already owns that decision.
