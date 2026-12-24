# ID docs-versus-code drift audit — slice 1: admission gate, signed envelope, canonical CBOR

Issue: #20792 (bounded slice claimed by lane 1937-M, 2026-12-10).
Baseline: claims read and verified at `developing-today/code` main
`1fb55381d50f5e2d3400fa7bc25c9da0f04c5198` (line numbers below are
that head's); the five audited source files were re-diffed against
this slice's branch base and are unchanged, so every verdict stands
at the landing head.

## Coverage statement

- Audited doc trees in this slice: the module-level design docs of
  three files —
  `pkgs/id/crates/id-core/src/admission_gate.rs`,
  `pkgs/id/crates/id-core/src/signed_envelope.rs`,
  `pkgs/id/crates/id-core/src/canonical_cbor.rs` —
  plus the item docs of the public items they export.
- Claims extracted: 24 checkable behavioural claims (aspirations,
  roadmap prose, and references to design statements outside these
  files were excluded or marked unverifiable).
- Verdicts: **holds 22 · drifted 1 · unverifiable 1**.
- Not covered by this slice (remains open on #20792): the book under
  `pkgs/id/book/`, the research tree, and every other crate's module
  docs.

## Method (re-runnable)

1. Read each module doc and item doc top to bottom; extract every
   sentence that asserts what the code does now (ordering, bounds,
   refusal semantics, encoding rules).
2. For each claim, locate the implementing code in the same file
   (or the one named helper) and compare behaviour, including
   boundary conditions (`>` vs `>=`, empty-input handling).
3. Record one row per claim: doc location, claim, code location,
   verdict, and — for drifted rows — a disposition.
   A later run re-derives the same claim list from the same three
   files and diffs verdicts against this baseline.

## Rows

| #   | Doc location                                                     | Claim                                                                                                                                                   | Code location                                                                                                                                                                                                                                             | Verdict                                                                        |
| --- | ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| 1   | admission_gate.rs module docs (gate runs, in order)              | The signed-envelope gate runs five stages in order: semantic validation, signature/payload verification, signer binding, tenant authorization, policy   | admission_gate.rs `admit` (stages commented 1–5 in that order)                                                                                                                                                                                            | holds                                                                          |
| 2   | admission_gate.rs module docs (invariant 1)                      | No unsigned-local exception: local producers sign before entering and get the same checks as wire bytes                                                 | admission_gate.rs `admit` runs `envelope.verify` for constructed envelopes; the only alternate path, `admit_transport_verified`, is itself disclosed in the same docs                                                                                     | holds                                                                          |
| 3   | admission_gate.rs module docs (stage 1)                          | Semantic validation bounds labels, enforces the strict field set, and requires a canonical decode/encode round trip                                     | admission_gate.rs `admit` stage 1: `body.to_value()`, `canonical_bytes()`, `Envelope::decode`, equality check                                                                                                                                             | holds                                                                          |
| 4   | admission_gate.rs module docs                                    | The only artifact of acceptance is `AdmissionReceipt`; its fields are private and it has no constructor outside this module                             | admission_gate.rs `AdmissionReceipt` (private fields; `from_recorded` is in-module and disclosed in the struct docs as a record, not a minting path)                                                                                                      | holds                                                                          |
| 5   | admission_gate.rs `AdmissionContext::new` docs                   | A context field that is empty, over `MAX_CONTEXT_BYTES` (255), or not visible ASCII is refused with `InvalidContext`                                    | admission_gate.rs `checked_context`: `!is_empty && len <= 255 && all(is_ascii_graphic)`; `MAX_CONTEXT_BYTES: usize = 255` (line 61)                                                                                                                       | holds                                                                          |
| 6   | admission_gate.rs `GatePolicy` docs + `Default`                  | The default policy admits every domain with the profile dispatch's default content budget                                                               | admission_gate.rs `GatePolicy::default`: empty set, `DEFAULT_MAX_CONTENT_BYTES` (= `64 << 30`, hash_profile.rs line 37)                                                                                                                                   | holds                                                                          |
| 7   | admission_gate.rs `GatePolicy::admitting` / `admits_domain` docs | An empty admitted set admits every domain; a non-empty set admits only its members                                                                      | admission_gate.rs `admits_domain`: `is_empty() \|\| contains(domain)` — exact set membership                                                                                                                                                              | holds                                                                          |
| 8   | admission_gate.rs `GatePolicy` struct docs                       | "A deployment narrows it, never widens it past the hard budget compiled into the profile dispatch"                                                      | admission_gate.rs `with_max_payload_bytes` accepts any `u64` with no ceiling check; stage 5 compares only against the policy's own value                                                                                                                  | **drifted** — see D-1                                                          |
| 9   | admission_gate.rs `ScopeBindingAuthorizer` docs                  | The body's context must equal the authenticated tenant scope exactly (invariant 6)                                                                      | admission_gate.rs `authorize`: `body.context == context.tenant_scope()`                                                                                                                                                                                   | holds                                                                          |
| 10  | admission_gate.rs `SignerDirectory` docs                         | The gate refuses any signer the directory does not know, and any body whose key is not the registered one                                               | admission_gate.rs `admit` stage 3: unknown signer and key mismatch both refuse with `SignerBinding`; principal must also equal the signer                                                                                                                 | holds                                                                          |
| 11  | admission_gate.rs stage-5 docs                                   | The body's domain must be admitted by the policy and the payload must fit the policy size budget                                                        | admission_gate.rs `admit` stage 5: refuses when `!admits_domain` or `payload_length > max_payload_bytes` (so length == budget fits)                                                                                                                       | holds                                                                          |
| 12  | admission_gate.rs `admit_transport_verified` docs                | The transport path shares the semantic, payload, tenant, and policy checks but does not claim the descriptor envelope itself was signed                 | admission_gate.rs `admit_transport_verified`: round trip, payload length + digest, principal binding, authorization, policy — no signature or directory check                                                                                             | holds                                                                          |
| 13  | signed_envelope.rs module docs                                   | `PayloadId` is the raw payload hashed exactly as carried; the raw BLAKE3 profile adds no prefix                                                         | id_shape.rs line 223: `HashProfile::RawBlake3_256 => Ok(*blake3::hash(bytes).as_bytes())`; id_shape.rs line 63 docs agree                                                                                                                                 | holds                                                                          |
| 14  | signed_envelope.rs module docs                                   | `EnvelopeId` is over `canonical_cbor(Envelope)` — body, raw payload, and signature — computed after signing and never written into the bytes it hashes  | signed_envelope.rs `Envelope::id` over `canonical_bytes()` of the whole envelope                                                                                                                                                                          | holds                                                                          |
| 15  | signed_envelope.rs module docs + `SIGNATURE_DOMAIN_PREFIX` docs  | The signature preimage is the fixed prefix (ending in a NUL), the length-framed signing domain, then `canonical_cbor(Body)`                             | signed_envelope.rs `signature_preimage`: prefix `b"id/signed-body/v1\0"`, `u32_be(len(domain))`, domain, canonical body bytes                                                                                                                             | holds                                                                          |
| 16  | signed_envelope.rs module docs                                   | Absent optional fields are omitted, never encoded as null, so each value has exactly one encoding                                                       | signed_envelope.rs `Body::to_value`: subject/graph/predecessor entries pushed only when `Some`                                                                                                                                                            | holds                                                                          |
| 17  | signed_envelope.rs module docs                                   | Every V1 field is critical: a reader rejects any field it does not know                                                                                 | signed_envelope.rs `Fields::new`: unknown key → `CborError::UnknownCriticalField`, for both body and envelope maps                                                                                                                                        | holds                                                                          |
| 18  | signed_envelope.rs `Body::to_value` docs                         | Domain or context empty or over `MAX_LABEL_BYTES` (256) is a `Field` error                                                                              | signed_envelope.rs `check_label`: empty → error, `len > MAX_LABEL_BYTES` → error; `MAX_LABEL_BYTES: usize = 256` (line 64). Note the deliberate asymmetry with row 5's 255-byte context bound — different fields, different contracts, each as documented | holds                                                                          |
| 19  | signed_envelope.rs `BODY_VERSION` docs                           | The module writes and reads body version 1 only                                                                                                         | signed_envelope.rs `Body::from_value`: `version != BODY_VERSION` → `UnsupportedVersion`                                                                                                                                                                   | holds                                                                          |
| 20  | signed_envelope.rs `Envelope::sign` docs                         | Signing refuses a key that is not the body's key, a non-Ed25519 suite, and a payload that does not match the body's length/digest commitment            | signed_envelope.rs `Envelope::sign`: `KeyMismatch`, then `check_suite`, then `check_payload`, in that order                                                                                                                                               | holds                                                                          |
| 21  | signed_envelope.rs `Envelope::verify` docs                       | Verification rejects weak (small-order) or non-torsion-free keys and strictly verifies the signature                                                    | signed_envelope.rs `Envelope::verify`: compression round trip, `is_weak`, `is_small_order`, `is_torsion_free`, then `verify_strict`                                                                                                                       | holds                                                                          |
| 22  | canonical_cbor.rs module docs                                    | The profile: shortest forms only, definite lengths only, unique sorted map keys, closed value model (no floats/tags), strict decoding with typed errors | canonical_cbor.rs `Reader::argument` (`NonShortestForm`, `IndefiniteLength`), map reader (`DuplicateKey`, `KeysOutOfOrder`), major 6/other → `UnsupportedType`, `decode_canonical` (`TrailingBytes`)                                                      | holds                                                                          |
| 23  | canonical_cbor.rs `validate_record` docs                         | Unknown critical fields reject; a non-text key rejects with `NonTextRecordKey` whatever the spec says                                                   | canonical_cbor.rs `validate_record` (line 401): non-map → `InvalidMapKey`, non-text key → `NonTextRecordKey`, critical-and-unknown → `UnknownCriticalField`; unknown non-critical keys fall through                                                       | holds                                                                          |
| 24  | admission_gate.rs module docs (first line)                       | The gate serves "both cores" and implements "cross-cutting invariants 1, 6 and 7 — statements S1.12–S1.20, S3.4–S3.10, S4.19–S4.28"                     | The two cores and the S-statement texts live in design documents outside the audited files; the invariant behaviours that are restated in these docs (rows 2, 3, 9) do hold                                                                               | unverifiable (referent outside the audited tree; restated behaviours verified) |

## Drift D-1 — GatePolicy hard-budget claim is not enforced

- Doc: `admission_gate.rs`, `GatePolicy` struct docs — "Mechanism,
  not behaviour — a deployment narrows it, never widens it past the
  hard budget compiled into the profile dispatch."
- Code: `GatePolicy::with_max_payload_bytes` stores any `u64`
  verbatim; nothing in `GatePolicy` or in stage 5 of `admit`
  compares the policy budget against `DEFAULT_MAX_CONTENT_BYTES`.
  A caller can therefore construct a policy whose budget exceeds
  the compiled-in hard budget, and stage 5 will honour it for the
  declared-length check. (The payload _content_ path still goes
  through `ProfileDispatch`, but the stage-5 size gate is the one
  this sentence describes.)
- Disposition: doc-wrong or code-wrong is a design call — either
  the sentence is deployment discipline (then it should say so, not
  state it as a property of the mechanism) or the type should
  enforce the ceiling. Filed as a follow-up issue for a normal
  lane; this audit series changes no production code and does not
  silently rewrite the doc claim.

## Follow-ups

- D-1 filed as code issue #21900 with this row as its evidence.
- Remaining #20792 scope (book, research tree, other crates) stays
  open on the issue for the next slice.

### D-1 resolution recorded December 12, 2026

[PR #21924](https://github.com/developing-today/code/pull/21924) resolved
[#21900](https://github.com/developing-today/code/issues/21900) by making
the constructor enforce the documented ceiling. The audit table above
describes the original revision, not the current implementation.

The [current gate and tests](../../pkgs/id/crates/id-core/src/admission_gate.rs)
retain budgets at or below the ceiling and clamp larger configured values.
Verify that contract from `pkgs/id`:

```sh
cargo test --locked -p id-core --lib gate_policy_budget_tests
```

This records the resolution and the focused test entry point. It does not
extend the audit to other configured limits, host deployments, or the
remaining docs trees under #20792.
