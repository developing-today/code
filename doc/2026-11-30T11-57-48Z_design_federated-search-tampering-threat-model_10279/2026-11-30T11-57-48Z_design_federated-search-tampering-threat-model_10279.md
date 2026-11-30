# Federated-search tampering threat model — B30 (#10279)

- Created: 2026-11-30T11:57:48Z · Lane: Archer 0537-I (alpha DRIVE) · Issue: developing-today/code#10279 · Parent: #9148
- Design basis: `doc/2026-11-13T03-40-00Z_design_id-atlas-summit/part-b/versioned-design.md`, section "Component dispositions and statement coverage" (settled design, V4). Statement IDs: S1.109, S1.110, S1.111, S1.112, S1.113.
- Tier: **contingent** (per the issue body). This record is the research-slice deliverable: the independently reviewable contract. Any implementation/adoption is triggered only by the versioned-design evidence threshold or a demonstrated abuse/workload need, and may conclude adopt-none.
- Manifest SHA-256 approval binding (from the issue body): `3b5bce3523945bf5adaa28739f0b90b7b70ff1d6522b4ac827246654e8ff6b06`.
- Oracle (from the issue body, model oracle): _"Invalid injection is rejected; omission is not asserted unless matching completeness claim and proof obligations exist."_ Verifier: an independent reference state machine or golden fixture in the dedicated integration test (`pkgs/id/crates/id-sync/tests/federation_b30.rs`); cryptographic tests use independent vectors, not the implementation under test.
- Rollback (from the issue body): mark remote result completeness unknown and stop federated integrity claims; preserve local-only search.

## 1. System and trust model

Federated search fans a query out from a local querier to remote responders (and possibly relays) and merges their signed responses into one result set. The components this model relies on have landed and are closed:

- **B17 (#10249, CLOSED)** — query/relay/response signature validation, end-to-end responder provenance, and stable request identity. This is the authenticity substrate: every response is bound to a responder identity and to the exact request it answers.
- **B29 (#10266, CLOSED)** — ack/recipient-list contradiction detection, evidence retention, a collusion threshold, and public-log integration. This is the accountability substrate: what a responder acknowledged, and to whom, is retained evidence that can be checked for contradictions and anchored in the public log.
- **#10160 (CLOSED)** — versioned capability-oriented port contracts (the 9110-02 scaffolding family): the federation/slices registry records the B30 module path (`pkgs/id/crates/id-sync/src/federation/slices/b30_search_integrity.rs`) without exporting it before it exists; #9110-09 (#10267's wiring) exports module outputs after they land.

Actors:

- **Honest responder** — answers completely and freshly from its committed index state.
- **Faulty responder** — crashes, lags, or serves a stale index without malice. Indistinguishable from a malicious responder at the protocol level for omission and staleness; the model therefore treats both under the same detection rules.
- **Malicious responder** — tampers with its own responses: fabricates results (injection), withholds matching results (omission), reorders results to bias ranking, or serves an old snapshot as current (staleness).
- **Malicious relay** — sits between querier and responders; can drop, delay, or replay traffic, but cannot forge B17 signatures.
- **Colluding responders** — two or more responders coordinating tampering; bounded by B29's collusion threshold (below).

Out of scope: compromise of the querier itself, compromise of a responder's signing key (a key-compromise event is an identity incident, not search tampering — provenance still attributes the bad responses to that identity), and result _relevance_ quality (an honestly signed but low-quality ranking is not tampering).

## 2. Injection — fabricated or forged results

**Attack.** A responder (or relay) inserts results the responder never held, attributes results to another responder, or replays a response to a different request.

**Detection: complete, at the gate.** B17 signature validation binds each result set to (a) the responder's identity and (b) the stable request identity. A fabricated result fails signature validation; a result attributed to another responder fails provenance; a replayed response fails the request-identity binding. Per the oracle's first leg, an invalid injection is _rejected_ — it never reaches the merge. A malicious responder can still sign fabricated content under its _own_ identity; that is not undetectable forgery but attributable misconduct: the signed response is retained evidence (B29), so the fabrication is provable to third parties after the fact and the identity can be excluded. Injection therefore splits into _forgery_ (prevented) and _lying under one's own name_ (attributable, evidence-retained).

## 3. Omission — silently withheld results

**Attack.** A responder returns a properly signed, well-formed response that simply leaves out matching results. Variants: total omission (empty response), selective omission (drop one item), and relay omission (a relay drops a responder's whole response).

**Detection: absent in general — this is the model's central negative result.** A missing result is indistinguishable from a result that does not exist. No signature scheme over the _returned_ set can prove anything about the _unreturned_ set. Omission becomes assertable only when two obligations both hold:

1. **A matching completeness claim** — the responder explicitly claims, in its signed response, that the returned set is complete for the query against a named, committed index state (an index commitment the responder can be held to).
2. **Proof obligations** — evidence against which the claim can be checked: the committed index state itself (or a proof over it), plus B29's cross-checks — recipient-list/ack contradiction detection catches a responder whose acknowledgements to different queriers disagree, and the public log anchors the commitments so they cannot be rewritten after a dispute.

Where either obligation is missing, the querier **must not assert omission** (the oracle's second leg) and must mark that responder's completeness **unknown** — the rollback posture, applied per-responder rather than globally. Relay omission is narrower: a dropped response is detectable as a _missing ack_ against B29's recipient list when the responder's ack evidence exists; without ack evidence it degrades to the same unknown state. Collusion raises the bar further: if responders at or above B29's collusion threshold coordinate, their mutual cross-checks stop being independent evidence, and completeness claims from that set carry no weight. Below the threshold, at least one honest cross-check survives and contradictions remain detectable.

## 4. Reordering — biased result order

**Attack.** A responder returns the correct set in a manipulated order to bias merged ranking (promote its own items, bury others).

**Detection: conditional on what is signed.** If the signed response covers the result list _as an ordered list_ (order is inside the B17 signature's scope), any post-signing reorder by a relay is a signature failure — prevented. Reordering by the responder _before_ signing is different: the responder is the authority on its own ranking, so its signed order is by definition its stated order; there is no independent ground truth for "correct" relevance order to contradict it. The honest contract is therefore: order is **attested, not verified**. A querier may apply its own re-ranking over merged results, but must not represent a responder's order as integrity-checked. Cross-responder interleaving at merge time is the querier's own policy and carries no responder-integrity claim either way.

## 5. Staleness — old answers presented as current

**Attack.** A responder (or a replaying relay) serves a response generated from an old index state, correctly signed at the time, as if it were current.

**Detection: bounded, via freshness binding.** Replay by a relay is prevented by the stable request identity (B17): an old response does not answer a new request. A responder re-signing stale content for a new request is detectable only if the signed response carries a freshness witness — the index epoch/state commitment it answers from — that the querier can compare against the newest commitment anchored in B29's public log. With the witness, staleness is detectable and quantifiable (the lag between the answered-from epoch and the logged epoch). Without it, staleness is **not detectable** and freshness, like completeness, must be reported as unknown rather than assumed. Staleness is also the one class where honest faults dominate: a lagging replica produces exactly this signature, so detection should drive exclusion-with-evidence, not misconduct claims, unless the lag is itself contradicted by the responder's logged commitments.

## 6. Detectability matrix (the explicit statement acceptance requires)

| Tampering class                             | Prevented                                                                                      | Detectable after the fact                                                                                                                                                         | Not detectable / not assertable                                                                                                          |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| Injection (forgery, cross-identity, replay) | Yes — B17 signature + provenance + request identity; invalid injection is rejected at the gate | Attributable when signed under the responder's own identity (B29 evidence retention)                                                                                              | —                                                                                                                                        |
| Omission                                    | No                                                                                             | Only where a completeness claim **and** proof obligations both exist (committed index state + B29 contradiction checks + public-log anchor); relay omission only via ack evidence | **Omission proof is absent in the general case.** Without claim + proof, omission must never be asserted; completeness is marked unknown |
| Reordering                                  | Relay reordering: yes, if order is inside the signed scope                                     | Responder's signed order is attested evidence of what it claimed                                                                                                                  | Responder-side ranking bias is not verifiable — order is attested, not verified                                                          |
| Staleness                                   | Relay replay: yes (request identity)                                                           | Yes, **iff** the response carries a signed index-epoch witness comparable to the public log                                                                                       | Without a freshness witness, staleness is undetectable; freshness marked unknown                                                         |

Collusion modifier: at or above B29's collusion threshold, cross-responder contradiction evidence loses independence and every "detectable" cell that rests on it degrades to "not assertable".

## 7. Disposition

Per the contingent tier, this record concludes **adopt-none for implementation at this time**: no demonstrated abuse or workload need is on record, and the two substrates the contract depends on (B17, B29) have only just closed. The contract above, the oracle, and the named test surface (`pkgs/id/crates/id-sync/tests/federation_b30.rs`, proposed command `cargo test -p id-sync --test federation_b30`) stand as the gate: when the evidence threshold fires, the implementation increment (`b30_search_integrity.rs`) is built to this model, test-first, and the completeness posture defaults to unknown wherever §3's obligations are unmet.
