# Classified graph-query capability serving — #22047 / IDEA-0003

## Request and current gap

The graph-query classification slice (#22478) added `ClassifiedGraphPolicy` for trusted direct evaluator callers. The bearer-cap functions in `pkgs/id/crates/id-caps/src/query_cap.rs` still construct only a graph-equality policy, so a capability grant alone can reach data above the caller's server-resolved clearance. Continue #22047 with one bounded slice: compose the existing cap grant and classification policy in the cap-serving seam.

## Design

Add explicit classified serving entry points alongside `serve` and `serve_path`. Each accepts a `ClassifiedQueryContext` containing trusted server-resolved graph classifications, clearance, and execution origin; callers can reuse one context without passing separate policy inputs at every call. The cap remains the authority input, so classification can only narrow its grant. Compose `ClassifiedGraphPolicy` over the cap's graph-only policy at serve time. Keep the existing expiry, digest or path-membership, and frontier checks ahead of evaluator execution and preserve their error classes. Existing unclassified entry points retain their documented grant-only behavior; this additive seam does not claim to wire every application endpoint.

Classification is per logical graph and uses the established rules: a missing label defaults to S2; a graph above clearance is withheld; remote S3 is denied even at S3 clearance; classifications, clearance, and origin are server-owned. The composed policy retains low-disclosure behavior and binds classification inputs into cursor authority generation. This does not implement SQL parsing, mixed-class row/field projection, endpoint wiring, or withholding notices.

## Verified when

Focused `id-caps` unit tests prove that classified serving through both a single-query cap and a path cap cannot read an authorized graph above clearance, while a permitted classification can read only the graph named by the cap. They also prove cap expiry, digest or membership mismatch, and frontier mismatch keep their existing `ServeError` class ahead of evaluator execution. The oracle is the evaluator result and `ServeError` class; the established `ClassifiedGraphPolicy` S0–S3/origin matrix remains the source of the classification rules. Run `cargo test -p id-caps classified_` on the pushed head with Fleet's remote test route.

## References

- [Graph-query classification slice](../2026-12-11T15-45-00Z_feature_graph_query_classification/README.md), especially its trust boundary and next-slice statement.
- [SQL/PGQ capability decision](../2026-11-08_decision_id5909_sql_pgq_capability.md).
- [Sensitivity-classification decision](../2026-11-11_decision_id5817_sensitivity_classification.md).
- `pkgs/id/crates/id-caps/src/query_policy.rs` — existing deny-wins classification decorator.
- `pkgs/id/crates/id-caps/src/query_cap.rs` — bearer-cap serving boundary.

---

## 2026-12-13T10-17-53Z Decision: bundle trusted serving policy inputs

The adapter needs a graph classification catalogue, clearance, and origin in addition to the capability. Keep that configuration in `ClassifiedQueryContext` and accept one context in each classified serve function. This avoids an eight-argument function interface and lets a server reuse one trusted context for single-query and path caps; it does not let query input choose or override any field.
