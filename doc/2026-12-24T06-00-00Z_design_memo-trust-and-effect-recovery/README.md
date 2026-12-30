# Shared memo trust, interrupted-effect recovery and channel rollback

Issues: [#22911](https://github.com/developing-today/code/issues/22911) (IDEA-0618) and
[#22971](https://github.com/developing-today/code/issues/22971) (IDEA-0325, IDEA-0341).

## Intent

Three contracts the research records describe but no code enforced:

1. A memo entry fetched from a hub or a peer must not be served on the delivering party's word.
   Reconstruction is admission (IDEA-0006); this says when a node may skip reconstruction.
2. A command whose reply was lost must recover without a second external effect, and without the
   current grant being bypassed by an old one
   ([retry-effects design](../2026-11-23T14-05-00Z_design_id_retry_effects/2026-11-23T14-05-00Z_design_id_retry_effects.md)).
3. A channel must never move back to older metadata because someone replays an old signed
   announcement; a rollback is a new, authorized decision.

All three are pure modules in `id-core`, with no store, network or clock, so any host or adapter can
use them.

## `id_core::memo_trust`

- `MemoReceipt`: a builder's Ed25519 signature over the memo key, output hash and next-snapshot hash,
  domain-separated and checked with `verify_strict`; weak keys are refused.
- `VerificationPosture`:
  - `AlwaysReconstruct` serves nothing on trust.
  - `TrustedBuilder` serves a receipt from a listed builder, but recomputes a share of entries
    (`spot_check_per_mille`). The draw is a keyed hash of the memo key under the node's own audit
    seed, so a builder cannot predict which entries a node checks. Listed builders disagreeing also
    forces a recomputation.
  - `Quorum { k }` serves only when `k` distinct listed builders signed the same result.
- `TrustLedger::audit` compares receipts with a recomputation and quarantines every builder that
  signed something else. The resulting `FraudProof` carries the signed receipt and the recomputed
  result, so other nodes can accept it after checking the signature and recomputing themselves. A
  quarantined builder counts for nothing under any posture.
- `partition_key` keys every memo key by a scope or tenant secret before it reaches a shared store,
  so nobody without that secret can probe whether an entry for a guessed input exists.

## `id_core::effect_recovery`

- `EffectRequest::id` binds principal, operation and effect id. `content_digest` covers the arguments
  too, and the ledger refuses the same id with different content.
- `EffectLedger` records `Intended`, `RemoteAccepted`, `Committed { receipt }` and `Uncertain`. A
  request commits at most once; a second, different receipt is refused.
- `recover` maps the design's table to an action under the grant held now: read the earlier receipt,
  resend under an idempotent provider, query a provider that supports lookup, refuse without
  disclosing anything when the grant allows neither sending nor reading, or stay uncertain when a
  resend could duplicate the effect and nothing can confirm it.
- `ChannelState` accepts a signed `ChannelDecision` only when its version is above the accepted one.
  Re-pointing at a digest it already verified requires a declared rollback checkpoint, which the
  caller's installation check must accept; a rollback to a digest it never verified is refused.

## Not covered here

- Where receipts, fraud proofs and channel decisions are gossiped and stored.
- Wiring `memo_trust` into `id_worlds::world_memo`'s shared tiers, and `effect_recovery` into the MCP
  and messaging adapters (#7917, #5534).
- B18 probe isolation beyond key partitioning (timing and size side channels of the shared store).

## Verification

Unit tests in both modules cover every posture, spot-check distribution and determinism,
quarantine and fraud-proof exchange, partitioning, the worked lost-reply case with a grant change,
content mismatch, each provider contract, replayed and forged channel decisions, and rollback
acceptance and refusal.
