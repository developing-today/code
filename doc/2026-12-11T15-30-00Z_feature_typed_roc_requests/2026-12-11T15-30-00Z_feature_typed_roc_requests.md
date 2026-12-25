# Typed Roc request generation — #21984, first slice

Lane any-n. The requested end state is a composer-generated closed `CapReq`/`CapResult` pair from Track D requirements and Track G purity. On the inspected baseline there is no composer implementation, and provider manifests describe arguments but not results.

This slice adds a library seam in `id-caps::roc_cap_req`: generate a deterministic closed Roc `CapReq` alias for conjunctive, unscoped required and optional request declarations. Names and scalar field types come from `PROVIDER_REGISTRY`; all selected providers must fit the declared purity. Unsupported kinds, nested JSON, scoped atoms and choice expressions fail closed rather than silently widening authority or inventing types. Optional request fields use an explicit closed `[Absent, Present value]` union. Tags use a `Req` prefix followed by uppercase hexadecimal UTF-8 bytes of the provider name to avoid punctuation collisions without a second naming registry. Output is only a declaration surface, not a grant or runtime enforcement boundary.

Verified when: the focused unit tests compare generated source with a golden Roc declaration, prove permutation/deduplication invariance, and reject unsupported declarations and purity violations. Tests use the registry schema and omission invariant as oracles. These are generator tests, not proof of Roc compiler acceptance.

## Verification — 2026-12-11, any-n

- Red at `82f90478ca9994887c701cf74a67015eccc6ca06`: [Fleet run 48816268296](https://github.com/dezren39/fleet/actions/runs/48816268296), pinned toolchain, `cd pkgs/id && cargo test -p id-caps --lib roc_cap_req`: 1 passed, 2 failed with `typed request generation not implemented` (expected golden/property failures).
- Green at `8ec6ce23d80653f193c9c35f04a89f6f6c2a496d`: [Fleet run 48815521664](https://github.com/dezren39/fleet/actions/runs/48815521664), `cargo +nightly test -p id-caps --lib roc_cap_req`: 4 passed, 0 failed; rustc 1.102.0-nightly (e25a27c33 2026-12-10). Later changes add test-probe rejection and correct the registration note; they were diff-reviewed, not covered by this green run.
- `git diff --check` passed; registry checker emitted no uncovered entry for `roc_cap_req.rs`. Read-only reviewer approved the bounded slice. No local build, full suite, or Roc compiler fixture was run.

## Remaining acceptance criteria

- Typed result-schema metadata, closed `CapResult`, and refusal handling remain unimplemented.
- Runtime JSON encoders/decoders and migration of `RocCap` consumers remain unimplemented.
- Scoped capability expressions and choice resolution need a grant-aware composer integration; this slice rejects them.
- Positive Roc compilation and negative undeclared-request/refusal-match compiler fixtures remain required before claiming compile-time guarantees.

References: [issue #21984](https://github.com/developing-today/code/issues/21984), [Track F R1](../2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md#proposal-r1--composable-typed-capability--purity-profiles-replacing-stringly-typed-roccap-json).

---

## 2026-12-13T10-18-39Z Update: pure capability profiles omit the declaration pair

The next composer seam treats an empty `CapRequirementsDoc` at `pure` purity as a pure profile with no generated capability declaration pair, rather than fabricating an inhabited request tag. This matches the existing `platform-pure.roc` contract: pure guests omit both the capability module and `wants`. Empty surfaces at other purity levels still fail closed. Non-empty surfaces still require a complete typed request/result pair; unsupported result schemas fail without partial output.

Verified when: the existing local Roc declaration emitter returns empty output for an empty pure profile; non-empty profiles retain their paired declarations. The oracle is the platform-pure omission contract plus exact generated source tests. This slice does not add runtime encoding, grants, or provider execution.
