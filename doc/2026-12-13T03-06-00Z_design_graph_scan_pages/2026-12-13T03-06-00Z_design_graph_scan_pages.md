# Indexed node queries for shared ID collections

A namespace scan used to collect every matching source hint before applying
the requested limit. Reading even a single named object stopped working
once the namespace exceeded 100,000 descriptors. Apps need to open a
particular document or fill a short list without materializing a collection.

## Plan

Use the existing native SQLite indexes. On a validated descriptor scan,
an ID equality selects a single object. An exact namespace and node name
determine one canonical descriptor ID. Keep all predicates in the evaluator
so conflicting bindings, missing fields and property predicates still apply.

For a namespace-only scan with a row-preserving projection, read in ID
order, validate each descriptor and verify its deterministic node identity
before counting it. Files can claim a node source without being a node.
Stop after the requested number of genuine matches. Retain independent
object and byte budgets on inspected candidates, including false hints.

For several authorized collections the first k distinct IDs of their union
must be among the first k in each collection. Each store has unique IDs.
Merge those bounded pages, resolve requested property keys across all
authorized stores, then run the ordinary deterministic evaluator once.
Unrestricted scope export, filtered scans, ordering, offsets and aggregates
still require complete candidates unless identity already proves a point
lookup. No schema migration, new wire fields or implicit permissions.

## Verified when

Compare generated overlapping stores against the pure full-snapshot query
for small inputs. Include a decoy that sorts before a valid node, a property
available only from another store and projections that need all inputs.
On a namespace with 100,001 real nodes, verify ordered index access without
a temporary sort, exact lookups and a short page against an independently
sorted ID list. Retain the full-scan limit. Report elapsed read time with the
workload and build profile as context, without a machine-specific threshold.

## References

- [Native storage](../../pkgs/id/src/graph/storage.rs)
- [Pure query evaluator](../../pkgs/id/crates/id-core/src/portable_graph/query.rs)
- [Node identity](../../pkgs/id/crates/id-core/src/portable_graph/plan.rs)
