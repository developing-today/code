# Graph-query classification boundary — #22047 / IDEA-0003

Lane oc-code-08. Atlas public-surface query `01a265c0-2a67-7056-b8b2-d2cfcfcdb957` searched the shareable context ceiling (personal caller ceiling); no disclosed hits, 184 withheld. Decisions below use live source, not absence of history.

## Intent and boundary

The bounded typed evaluator and query capabilities already exist. The missing composition is graph authority AND data clearance. Add `id_caps::query_policy::ClassifiedGraphPolicy`, a server-side `GraphReadPolicy` decorator for direct `id_core::graph::query::run` callers. It never grants a graph the underlying policy denies. Classifications and clearance are trusted server inputs, not client assertions. An absent graph classification defaults to S2 Confidential; S3 Restricted is local-only even with S3 clearance. Use a query-data sensitivity type distinct from provider-manifest risk classification.

This slice classifies whole logical graphs uniformly. A serving layer must supply the maximum effective classification of all data in each graph; it must not use this adapter to pretend mixed-class rows/fields have been filtered individually. A missing classification is safe only for genuinely unclassified data, not for a missing known S3 label. Classification lookup, clearance and local/remote origin are resolved by the trusted server before evaluation. This is a library policy seam, not a new unauthenticated query endpoint.

The existing `query_cap::serve`, `serve_path`, and `query_ceiling::serve_within_ceiling` construct their own policies and are unchanged. They do not automatically acquire classification enforcement. Additive classified capability-serving integration is the next slice. SQL parsing, backend selection, row/field refinement, withholding notices, owner override and audit integration remain outside this slice; it does not claim the full #5817 table-query contract.

## Cursor and disclosure decisions

Use low-disclosure evaluation for all denied graphs, including explicitly named ones: hidden graphs must behave like absent graphs, before joins and step accounting. This is intentionally stricter than the inner policy's disclosure setting. Forward its authority generation into a domain-separated generation bound also to clearance and execution origin. The evaluator already binds cursor scope to the effective readable graph set; a classification change that removes/adds readable data invalidates the cursor through that scope. Do not hash the entire classification catalogue into generation: relabeling a hidden graph would otherwise leak through cursor errors. Relabeling that leaves visibility unchanged does not change effective read authority.

## Verified when

A remote-first narrow `cargo test -p id-caps --test query_policy` run proves:

- exhaustive S0–S3 classification × clearance × origin × grant truth-table;
- absent classification defaults to S2 and classification never widens grants;
- real evaluator joins cannot cross a hidden graph, and paired worlds differing only in hidden facts produce identical rows, cost, frontier and cursor bytes;
- cursor resume refuses changed clearance/origin or underlying authority generation.

Start from a compiling deny-all decorator scaffold: authorized reads fail the acceptance oracle, rather than a missing API/import causing compilation failure. Then implement the predicate and rerun. Register the integration test in `.github/test-suite-registry.json`.

## References

- [SQL/PGQ decision](../2026-11-08_decision_id5909_sql_pgq_capability.md), typed patterns and server-side authorization.
- [Classification decision](../2026-11-11_decision_id5817_sensitivity_classification.md), §§1–5, 8.
- `pkgs/id/crates/id-core/src/graph/query.rs`, existing policy/cursor/evaluator seam.
- `pkgs/id/crates/id-caps/src/query_cap.rs`, existing bearer-query scope.
