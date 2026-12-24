# Design: fail-closed storage binding and zero-leak path-set leaves (#23162)

- **Issue:** [#23162](https://github.com/developing-today/code/issues/23162), inventory IDEA-0015 and IDEA-0445
- **Related:** #7612 (Falcor-style path-set navigation), #21498 (`id.storage-needs/v1`), #21513, #18437, #20785
- **Sources:**
  [Falcor and app-storage supplement](../2026-12-11T08-35-00Z_research_supplement-falcor-streaming-app-storage/README.md)
  (annotation B9),
  [Track B](../2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md) (§3, §6),
  [Track C](../2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md) (§2.2, invariant NI-1 and leak
  vector 1), and the Falcor JSON Graph specification (`$ref`, `$atom`, `$error`).
- **Code:** [`id-caps/src/storage_binding.rs`](../../pkgs/id/crates/id-caps/src/storage_binding.rs),
  [`id-caps/src/storage_needs.rs`](../../pkgs/id/crates/id-caps/src/storage_needs.rs),
  [`id-caps/src/query_cap.rs`](../../pkgs/id/crates/id-caps/src/query_cap.rs),
  [`id-core/src/graph/query.rs`](../../pkgs/id/crates/id-core/src/graph/query.rs)
- **Status:** decision record. Part 2 is enforced in code by this change; part 1 is the contract the path-set
  navigation work (#7612) must meet and names the existing checks it builds on.

## Intent

The B9 annotation found two gaps between the research tracks. Track B adopts Falcor's `$error` sentinel for path sets
without saying what an unauthorized path returns, which can contradict Track C's zero-leak invariant. Track B also
mentions `id.storage-needs/v1` once without saying what happens when an operator's store cannot meet a declaration.

This record closes both. Part 1 says what an unauthorized path-set leaf looks like. Part 2 says how the storage binding
refuses, and adds the one check the binding was missing: journal ordering.

## Part 1: zero-leak path-set leaves

### Rule

A path-set read served to a caller who is not the owner of the data MUST make an unauthorized leaf indistinguishable
from an absent one.

1. **Unauthorized equals absent.** A path whose target the caller may not read is answered exactly as a path whose
   target does not exist: the leaf is elided from the response, or, where the response must hold a value for every
   requested path, it is `{"$type": "atom"}` with no `value` (Falcor's boxed null). The two cases must produce the
   same bytes.
2. **No permission sentinel.** `$type: "error"` is never used to say "you may not read this". An `$error` leaf may only
   carry a fault that would read the same whether or not hidden data exists: a malformed path, a range over the cap
   (rule 4), or the caller's own budget running out. A `permission_denied` value is allowed only when the caller
   already holds a discovery capability for the parent container, so the leaf's existence is not news to them.
3. **No traversal through hidden hops.** A `$ref` is followed only when the caller may read both the referring node and
   the target, as Track C's leak vector 6 sets out. A reference into hidden data is treated as an absent leaf, and the
   path stops there. It is not reported as a broken reference.
4. **Bounded ranges.** Every range segment (`{from, to}` or `{from, length}`) has a cap the server states before
   evaluation, never larger than the profile's row ceiling. A request over the cap is refused as a whole, before any
   data is read. A short or empty range result is never a refusal, so it cannot reveal how many hidden entries sit in
   the range.
5. **Counters see only visible data.** Lengths, totals, cursor bytes, expiry metadata (`$expires`) and step budgets
   are computed over the caller's visible set alone (Track C invariant NI-1).

### Where the existing code already stands

- `id_core::graph::query::DisclosureProfile::LowDisclosure` already treats an unauthorized named graph as empty: zero
  candidates, zero scanned steps, no `UnauthorizedGraph` error. Path-set serving for remote, agent and untrusted
  callers MUST run under `LowDisclosure`. `DiscloseUnauthorized` stays for the owner and operator, who are allowed to
  learn the graph exists.
- Unreadable assertions are never visited, so they cannot change a result, a frontier, a cursor or a cost. That is
  rule 5 for the graph layer.
- `query_cap::serve_path` refuses before evaluation, and its refusals (`Expired`, `DigestNotInSet`,
  `FrontierMismatch`) describe only the caller's own cap and the frontier of the one graph the cap names. They are
  rule 2's allowed faults: the same answer comes back whether or not hidden data exists.
- The profile's `row_ceiling` is the upper bound for rule 4's range cap.

### What #7612 must add

The Falcor-style lowering (IDEA-0015) does not exist yet. When it lands, it must turn rules 1 to 5 into tests built
the same way as the paired-world tests in `id-core/tests/graph_non_interference.rs`: two stores with the same visible
set and different hidden data must give byte-identical path-set responses, including sentinels, lengths and range
refusals. Any off-the-shelf Rust Falcor crate (IDEA-0445) is judged against these rules first, and one that emits
`$error` for authorization failures needs a wrapper or is not used.

## Part 2: fail-closed `id.storage-needs/v1` binding

### Rule

The binding check (`bind_storage_needs`) runs at pre-flight, before the app launches. For each declared need it either
names the store that serves it or lists every reason it falls short. A required need with any shortfall blocks launch
(`BindingReport::is_launch_ready`). Nothing is assumed: **a store offers only what it lists.**

| Declared requirement                    | Operator plane field         | Shortfall when unmet                         |
| --------------------------------------- | ---------------------------- | -------------------------------------------- |
| A bound store at all                    | `[storage.bindings]`         | `NoBinding`                                  |
| The need's kind                         | `kinds`                      | `KindNotServed`                              |
| Durability floor                        | `durability`                 | `DurabilityBelowNeed { offered, floor }`     |
| Journal ordering (strict or causal)     | `orderings` (new, #23162)    | `OrderingNotOffered { wanted }` (new)        |
| Range reads, atomic batches             | `range_read`, `atomic_batch` | `FeatureMissing { feature }`                 |
| Scratch wiped at session end            | `session_wipe`               | `ScratchNotWipable`                          |
| Footprint within the remaining capacity | `max_bytes`                  | `CapacityExceeded { need_bytes, remaining }` |

Two properties make the check fail closed:

- **Missing means no.** A feature the store does not list is not offered. The booleans default to `false`, and a
  missing `orderings` list is the empty set, so a journal bound to such a store falls short instead of being assumed
  to get the ordering it declared.
- **Typos are refused, not dropped.** An unknown, repeated or mistyped value in the plane (`orderings = ["linear"]`,
  a repeated kind, a size given as a string) is a parse error that names the store and field. A typo can never turn
  an intended offer into the default.

### The ordering gap this change closes

`storage_needs` already parsed a journal's `ordering` (`strict_chain` or `causal_dag`), but the binding never checked
it, so a causal-DAG journal could bind to a store that only keeps one linear chain. The plane now carries an
`orderings` list per store, and the binding reports `OrderingNotOffered` when the journal's ordering is not in it. The
match is exact: a store that keeps both lists both. One that keeps a strict chain does not serve a causal DAG,
because it would refuse or reorder concurrent appends the app expects to keep. One that keeps a causal DAG does not
serve a strict chain either, because it would admit branches the app expects never to see.

### Tests

The oracles live in `storage_binding.rs`:

- `a_journal_on_a_store_without_its_ordering_is_a_shortfall`: no list, an empty list and the wrong ordering each
  block launch, while a key-value need on the same store still binds.
- `a_store_that_keeps_both_orderings_serves_either_journal`, which also checks the shortfall's message.
- `mistyped_orderings_are_refused`.

The existing tests' plane fixtures now declare `orderings = ["strict_chain"]` on their journal stores.

## Not in scope

- Opening the bound store at runtime, and checking at runtime that a store keeps the ordering it claims. That is the
  runtime slice of #21498.
- The Falcor lowering itself (#7612) and the crate evaluation (IDEA-0445). Part 1 is the contract they must meet.
