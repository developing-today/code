# Fixed rate terms on verified join grants

Lane: `oc-code-07`. Issue: [#18853](https://github.com/developing-today/code/issues/18853).

## Intent and boundary

Expose the existing `AbuseTerms::default()` through `agent_delegation::JoinGrant`, the library authorization result. This is a first carrier slice, not completion of configurable grant-level abuse controls. Cost and audience remain unimplemented.

## Decision

The verified result carries the current fixed world-chat rate posture. Terms are derived locally, not supplied by the caller, and are not part of the signed delegation or its `proof_ref`. No serialized or signed bytes change. The live world-chat evaluator continues to use its existing default terms; this library result does not install a runtime policy.

The manifest alternative would require reconciliation, persistence and runtime enforcement plumbing, so an inert manifest setting would be misleading. Adding the field to `JoinGrant` is a Rust source compatibility change for external struct literals; repository construction is centralized in `verify_join`.

## Verified when

Successful direct, audited and hosted-edge join authorization returns the canonical default rate terms and those terms validate. Existing signature, expiry, role and target refusal tests remain unchanged and pass. The oracle is equality with the same default terms used by the world-chat evaluator, not a configurable-policy claim.

Command: `cargo test -p id-caps agent_delegation --lib` from `pkgs/id`, dispatched remotely. No assertion of a passing run is made by this design record.

## Next slices

Define authority and attenuation rules before accepting configurable terms. Connect those authenticated terms to live participant admission, including refusal-coalescing windows and bucket transitions. Then add audience/cost only with concrete consumers.
