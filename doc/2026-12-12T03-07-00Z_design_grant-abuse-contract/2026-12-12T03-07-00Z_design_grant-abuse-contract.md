# Design: grant-level abuse authority, audience, cost, and bucket transitions

- Date: 2026-12-12
- Status: **design contract complete; implementation not started**
- Issue: [#23196](https://github.com/developing-today/code/issues/23196), the remaining grant-level abuse terms from [#18853](https://github.com/developing-today/code/issues/18853)
- Scope: signed authority and monotonic attenuation for audience, rate, and cost; admission semantics; live bucket transitions; wire and journal compatibility.

## 1. Decision summary

A verified join grant may carry nondefault abuse terms only when those terms are covered by an owner-signed binding ceiling and are themselves covered by the issuer's signature. The terms are claims about one identified world and operation, not transport-token metadata. Verification derives the effective terms and provenance; it does not trust caller- or host-supplied values.

Attenuation is per dimension:

- **Audience:** a subset of the parent audience, with no wildcard expansion.
- **Rate:** no larger burst and no faster effective refill than the parent.
- **Admission cost:** no lower cost than the parent; higher cost is more restrictive.

The limiter is shared by `(world, participant, audience, limiter-class)`, not by grant ID or proof reference. Replacing or adding a grant therefore does not mint a fresh bucket. At a live policy change, refill under the old policy to the change instant, preserve the absolute token balance, clamp it down if the new capacity is smaller, never top it up when capacity grows, then refill at the new rate from that instant onward.

The existing chat bucket remains runtime state, not journal state. Replay of `ChatRefused` remains audit-only and does not reconstruct tokens. A process restart consequently starts a new bucket at its configured initial capacity; that bounded restart exposure is explicit and is not made durable by this design. A requirement for restart-proof limits needs a separately designed durable limiter, not per-message journal writes hidden in this change.

## 2. Current facts and vocabulary

On the current main base, `RoleBinding` and `Delegation` use domain-separated `v1` canonical bytes; the owner signs the binding and the depth-1 delegation. `verify_join` checks those signatures and derives a `JoinGrant`. The grant currently attaches `AbuseTerms::default()` locally: this is not a signed claim and is not live enforcement (`pkgs/id/crates/id-caps/src/agent_delegation.rs`, `abuse_terms.rs`).

`AbuseTerms` currently contains only `chat: RateTerms`; the historical default is 50 chat frames per 10 seconds. Audience and admission cost have no consumer. `WorldCore::prepare_chat` authorizes, sanitizes and bounds the message, then consumes one participant-keyed frame token before returning a prepared event (`pkgs/id/crates/id-worlds/src/world/core/operations.rs`).

`ChatRefused` is coalesced to at most one journal entry per participant per configured chat window. Its journal version is 24; replay ignores the entry and does not restore abuse buckets. Safety reports and operator blocks are separate replay-inert audit entries at version 25 (`world/journal.rs`, `world/core.rs`, `world/tests.rs`). Preserve those contracts.

Terms used below:

- **Issuer:** the key whose signature authorizes a binding or delegation. Today, the `RoleBinding.owner` is the issuer and the only allowed delegation issuer.
- **Ceiling:** the maximum authority an issuer may put into a grant. It is not the effective grant.
- **Effective terms:** the verified, attenuated policy carried by `JoinGrant` and consumed by the admission policy point.
- **Audience:** a typed identifier for the operation(s) on which a term applies, not an arbitrary caller string or a UI label.
- **Bucket:** runtime token state for one stable world/participant/audience/limiter-class key.

## 3. Authority and monotonic attenuation

### 3.1 Who may issue

1. The world owner is the root issuer. The owner-signed role binding carries an `AbuseCeiling` for the bound world, agent, and role. The role's configured ceiling must also fit the implementation's hard safety bounds (including the existing `MAX_BURST` and `MAX_WINDOW_SECS`).
2. The owner signs each delegation's explicit effective `AbuseTerms`. The verifier requires the delegation issuer to equal the owner in the verified binding, exactly as it already does for scopes. A host, joiner, relay, or valid transport token cannot create or widen terms.
3. Current delegation depth is one. No holder may issue a subgrant. If delegated issuance is added later, it must be a separate protocol change: a parent must explicitly carry per-dimension delegation authority and a child must attenuate that parent. No authority is inferred from possession of a `JoinGrant`.
4. The binding ceiling limits the owner-issued delegation; the hard service bounds limit both. Invalid, missing-required, unknown, or unsupported terms fail verification closed. There is no partial grant and no fallback to a more permissive default.

### 3.2 Attenuation rules

The effective terms must satisfy all of the following before a `JoinGrant` is returned:

- **Audience:** `effective.audience ⊆ binding.abuse_ceiling.audience`; each audience also requires the corresponding `WorldScopes` capability. Empty audience is valid but grants no admission operation. Wildcards, prefixes, and implicit “all operations” are not part of v2.
- **Rate:** `effective.chat.burst <= ceiling.chat.burst` and the effective refill rate is no greater than the ceiling's. For the current `RateTerms`, compare the actual discrete evaluator rate (`burst / window_secs`, using the same whole-unit-per-second semantics as `bucket_limits`) rather than comparing window length alone. Both terms must validate against hard bounds. A smaller burst with a faster refill is not attenuation.
- **Admission cost:** `effective.cost_units >= ceiling.minimum_cost_units` for the applicable audience. Costs are positive bounded integers in the declared cost unit. An issuer can make a grant more restrictive by raising the cost; a grant cannot lower its parent's minimum cost.
- **Identity and expiry:** all terms are bound to the same verified world, agent, role, and delegation lifetime as the other grant authority. They do not outlive the delegation.

If the effective policy combines multiple valid grants for the same audience, the resolver takes the restrictive meet: minimum burst, minimum refill rate, and maximum admission cost. The bucket remains shared across those grants. A newly added permissive grant cannot loosen another still-effective grant; when a stricter grant expires or is revoked, any resulting policy increase uses the normal no-top-up transition below.

### 3.3 Provenance in the verified grant

`JoinGrant` carries the verified effective terms and a provenance reference to the signed source claims, including the binding and delegation versions/digests used to derive them. The runtime receives the verified `JoinGrant`, not an independently supplied `AbuseTerms` value. A proof reference for v2 must commit to the signed abuse claims; logging may use that digest and stable term identifiers, but must not log raw user content or unrelated private audience data.

## 4. Audience and admission cost

### 4.1 Audience matching

The first audience is the typed operation `world.chat.send`, scoped to the exact `world` already in the grant. The admission point obtains the operation and world from its server-side call context; it does not accept them from chat text or an untrusted transport header. Matching is exact after canonical decoding. A mismatch is a permanent authorization refusal, is checked before bucket lookup/debit, and consumes no rate tokens. It must not return the set of other audiences that the grant permits.

Future operation audiences may be added as new typed identifiers. They must name their own authorization capability, cost unit, and limiter class. An unknown audience is rejected, not treated as a wildcard or ignored.

### 4.2 Cost unit and charging point

For the first implementation, `world.chat.send` costs whole **chat-admission units**. One accepted chat line costs 1 unit, preserving today's default behavior. The owner may authorize a higher fixed per-line cost within the hard bound. Message byte length remains governed by the existing byte limit; this design does not silently equate bytes with admission units.

The server selects the operation's cost from the verified grant terms. The client cannot choose its own price or submit a cost value. Audience and capability checks, message validation, sanitization, and empty-message checks happen before charging. The admission actor then reserves the required units at one serialized linearization point. The reservation commits with the accepted event; if persistence fails before the event is committed, the reservation is released exactly once. If the commit outcome is ambiguous, resolve it by the event's journal/sequence identity before either retrying or refunding, so a retry cannot receive a free duplicate admission.

A cost greater than the bucket's burst capacity is permanently unreachable and returns the existing `RequestTooLarge`-class refusal without a retry hint. If cost equals available tokens, admission succeeds and leaves zero. If cost is within capacity but exceeds currently available tokens, admission is temporarily rate-limited with the existing bounded retry behavior. Refusals do not debit tokens.

## 5. Stable bucket and policy-change transition

### 5.1 Identity and initial state

The bucket key is `(world_id, participant_id, audience_id, limiter_class)`. It is intentionally independent of grant ID, proof reference, session ID, and policy revision. Rejoining, renewing a delegation, or receiving another grant for the same audience therefore cannot evade the current bucket. Separate audiences have separate buckets only when the owner explicitly authorizes separate limiter classes; implementations must not create one bucket per grant by default.

A bucket is initialized to the authorized capacity when the participant first becomes subject to that audience policy. Thereafter, only successful admission consumes units; refill uses monotonic time. Wall-clock corrections do not refill or empty a bucket.

### 5.2 Transition alternatives

| Policy                            | Behavior on change                                                                                                                                                                                                                    | Rejected/selected                                                                                                                                                 |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Reset                             | Recreate a full bucket at the new capacity.                                                                                                                                                                                           | Rejected: every grant renewal or policy edit can mint a fresh burst, including when the new policy is stricter.                                                   |
| Scale proportionally              | Preserve the old percentage-full, scaled to the new capacity.                                                                                                                                                                         | Rejected: increasing capacity can manufacture tokens, and rounding makes the result less auditable.                                                               |
| Carry absolute balance (selected) | Refill under the old policy up to the transition instant; preserve the resulting token count; clamp down to a smaller new capacity; do not top up for a larger capacity; apply the new refill rate only after the transition instant. | Selected: it never grants a free burst at a change, treats consumed tokens as still consumed, and gives deterministic behavior with the existing monotonic clock. |

### 5.3 Transition algorithm and edge behavior

A policy change is applied atomically by the admission owner:

1. Identify the stable bucket key and monotonic transition instant `T`.
2. Refill the existing bucket through `T` using its old capacity and old refill rate; clamp to the old capacity.
3. Set `tokens = min(refilled_tokens, new_capacity)`. In particular, a larger new capacity does not increase `tokens`.
4. Set the new capacity and refill rate and set the refill anchor to `T`. Do not backdate new-rate refill.
5. Record the effective policy revision/digest with the bucket. Reapplying the same revision is idempotent. A stale revision cannot roll the bucket back to old, more permissive terms.

A lower capacity may discard tokens above that capacity immediately. A lower refill rate applies from `T`, not retroactively. An increase in capacity or rate may make future admissions less restrictive only because the issuer authorized it; it still cannot restore already-spent tokens or produce an immediate top-up. Raising admission cost takes effect at `T`; old tokens remain in the same units and may now be insufficient for one admission. Expiry/revocation of a grant changes the active effective policy through this same transition, never by replacing the bucket.

### 5.4 Change ordering and failure

The policy revision and bucket transition must be serialized with admission for the same key. No request may be admitted half under the old policy and half under the new one. If the new terms fail validation, if the revision is stale, or if provenance cannot be verified, keep the old bucket state and refuse the grant/policy update; do not silently reset or substitute defaults. If admission cannot obtain a trusted monotonic time or complete the atomic reservation/commit protocol, fail closed without recording a successful admission.

### 5.5 Refusal coalescing across changes

Keep refusal coalescing independent of grant ID, proof reference, and policy revision; grant rotation must not create another journal slot. A policy change does not clear an already-open coalescing interval. The interval duration is captured when its first refusal is journaled, so a shorter new rate window cannot make a second refusal record appear early. When that interval expires, the next refusal uses the then-current chat window and opens a new interval. If persisting the audit entry fails, preserve the existing reply behavior and do not claim the refusal was durably recorded. This keeps `ChatRefused` version 24 and its one-entry-per-participant-window shape intact.

## 6. Wire, backward compatibility, and replay

- Do not change the canonical bytes or signature meaning of `role-binding/v1` or `delegation/v1`.
- Add explicit v2 signed forms for nondefault abuse claims. The binding v2 includes the owner-authored abuse ceiling; delegation v2 includes the exact effective abuse terms and policy revision. Canonical encoding is domain-separated and length-delimited, with every term and version included in signed bytes. Unknown versions, unknown fields, duplicates, malformed values, and omitted required v2 fields are rejected.
- A valid v1 binding/delegation continues to verify under its existing rules and derives only the fixed historical default terms. V1 cannot express nondefault terms. Do not reinterpret absent v1 fields as attacker- or host-selected policy, and do not rewrite old signatures.
- `JoinGrant` is an in-memory verified carrier. Adding fields may affect Rust struct-literal callers, but does not itself change journal bytes. Any external or persisted grant encoding must be versioned separately and must preserve the verified provenance.
- Keep `ChatRefused` version 24's wire shape and replay-inert behavior. Keep the version-25 safety report/block audit entries unchanged. A future journal entry or changed serialized shape requires its own version and explicit old-reader behavior; never change v24/v25 replay semantics in place.
- Buckets remain ephemeral runtime state in this design. Replaying existing grants and refusal audit entries does not rebuild token balances. A restart begins a fresh capacity once; this is a documented residual bounded by the burst, not a claim of durable abuse enforcement. If that residual is unacceptable for deployment, implementation must stop for a separate durable-state design rather than quietly adding a write per chat line.

## 7. Decision table and follow-on Rust test oracles

These are design oracles for later implementation; none is claimed to exist or pass in this slice.

| Scenario                                                                     | Expected grant/admission/bucket result                                                                                                                                                                                | Follow-on test oracle                                               |
| ---------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| Authorized nondefault terms within the signed binding ceiling                | Join verifies; `JoinGrant` carries exactly the signed audience/rate/cost and provenance digest. Admission for that audience uses those terms.                                                                         | `verified_join_carries_authorized_abuse_terms_and_provenance`       |
| Unauthorized widening (audience added, burst/refill raised, or cost lowered) | Verification refuses the whole grant. No partial grant, default fallback, or bucket mutation.                                                                                                                         | `verify_join_refuses_each_abuse_dimension_widening`                 |
| Audience mismatch                                                            | Admission refuses before touching the bucket; no rate tokens are consumed and no permitted-audience list is disclosed.                                                                                                | `chat_audience_mismatch_refuses_without_bucket_debit`               |
| Exact cost/rate boundaries                                                   | Cost equal to available tokens succeeds; one unit above available but not above capacity is temporary refusal; cost above capacity is permanent and offers no retry; a refusal does not debit.                        | `grant_admission_cost_obeys_exact_bucket_boundaries`                |
| Policy change mid-window                                                     | Refill old terms to `T`; carry absolute tokens, clamp only on a smaller capacity, never top up on a larger capacity, and refill only at the new rate after `T`. Grant rotation does not change the stable bucket key. | `grant_policy_transition_carries_bucket_without_reset_or_top_up`    |
| Same-audience overlapping grants                                             | Their effective restrictive meet is used in one shared bucket; switching grant/proof refs cannot buy a fresh burst.                                                                                                   | `overlapping_grants_share_restrictive_subject_audience_bucket`      |
| Legacy signed v1 grant                                                       | Existing signature still verifies and yields only fixed default terms; no serialized v1 bytes change.                                                                                                                 | `legacy_v1_join_derives_defaults_without_changing_signed_bytes`     |
| Journal replay and refusal coalescing                                        | `ChatRefused` remains version 24, coalesced, and replay-inert; safety report/block entries remain version 25 and replay-inert; bucket balances are not reconstructed.                                                 | `grant_terms_preserve_refusal_journal_versions_and_replay_contract` |

The semantic oracle is the table: every listed input has one stated result, each result follows the invariants above, and each row names a focused test. The test names are proposed follow-on work, not evidence of implemented behavior.

## 8. Implementation seam and non-goals

The first implementation seam is the verification path that returns `JoinGrant`: parse and validate signed v2 binding/delegation claims there, enforce all attenuation dimensions, and return effective terms plus provenance. The admission seam is `WorldCore::prepare_chat` / the actor's serialized persistence path: obtain the verified grant terms, check the server-derived audience, reserve cost against the stable participant bucket, and commit/refund the reservation atomically with event admission. Do not add a parallel limiter or read unsigned policy directly from transport configuration.

This record does not implement Rust types, wire parsing, term negotiation, journal entries, admission charging, runtime enforcement, or deployment configuration. It does not change refusal coalescing, report/block visibility, the existing default limits, or historical signatures. Those are follow-on implementation concerns governed by this contract.

## 9. References

- [Issue #23196](https://github.com/developing-today/code/issues/23196) — grant-level cost and audience terms.
- [Issue #18853](https://github.com/developing-today/code/issues/18853) — abuse-terms acceptance and remaining design scope.
- [PR #20246](https://github.com/developing-today/code/pull/20246) — fixed default terms on verified `JoinGrant`; explicitly not configurable policy or live enforcement.
- [PR #19005](https://github.com/developing-today/code/pull/19005) — coalesced, replay-inert chat-refusal audit entry.
- [PR #19153](https://github.com/developing-today/code/pull/19153) — replay-inert report/block audit entries.
- `pkgs/id/crates/id-caps/src/agent_delegation.rs` — current binding, delegation, and verified grant.
- `pkgs/id/crates/id-caps/src/abuse_terms.rs` — current fixed default `AbuseTerms` and rate semantics.
- `pkgs/id/crates/id-worlds/src/world/core/operations.rs` — current chat admission and refusal coalescing.
- `pkgs/id/crates/id-worlds/src/world/journal.rs` — journal version contracts.
