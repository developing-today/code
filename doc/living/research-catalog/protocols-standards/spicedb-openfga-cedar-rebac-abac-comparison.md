# Zanzibar ReBAC vs. Cedar ABAC: Hybrid Authorization Architecture

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Scope & Why It Matters

Relationship-Based Access Control (**ReBAC**—Zanzibar, SpiceDB, OpenFGA) excels at graph-traversal permissions (_"is user U a member of team T that owns folder F?"_) backed by distributed SQL like [CockroachDB](../software-tools/cockroachdb-multiregion-raft-follower-reads.md) or Spanner, whereas Attribute-Based Access Control (**ABAC**—AWS **Cedar**, OPA/Rego) excels at stateless, formally verifiable policy rules (_"allow only during business hours from approved jurisdiction J"_). Mapping a clean hybrid boundary prevents stuffing dynamic runtime attributes into ReBAC relationship tuples.

## Research Questions for `r2` Promotion

1. **SpiceDB Caveats vs. External Cedar Evaluation**: Compare SpiceDB's CEL-based caveats against two-stage evaluation (ReBAC graph check + Cedar policy check).
2. **Consistency & ZedTokens on Multi-Region CockroachDB**: Measure `CheckPermission` p99 latency with `REGIONAL BY ROW` / Follower Reads vs. strict linearizable reads to avoid the Zanzibar "new enemy" problem.
3. **Wasm Edge Policy Evaluation**: Benchmark compiling Cedar's Rust evaluator to Wasm32 for Cloudflare Workers edge pre-filtering.

## Related Catalog Entries

- [CockroachDB Multi-Region SQL: Survival Goals & Follower Reads](../software-tools/cockroachdb-multiregion-raft-follower-reads.md)
- [ID Graph v1 Protocol](../protocols-standards/id-graph-v1.md)
- [Security & Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)

## Initial Sources

- [CockroachDB Docs — Multi-Region & Scale Cookbook](https://docs.cockroachlabs.com/docs/cookbook/order-management/multi-region-and-scale)
