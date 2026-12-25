# IETF RFC 7583 -- DNSSEC Key Rollover Timing Considerations

- **Batch**: `21513-b534` (`code-producer-seat`, Track E, cells `E709-E711`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: S. Morris, J. Ihren, J. Dickinson, and W. Mekking, "DNSSEC Key Rollover Timing Considerations", IETF RFC 7583, October 2015 (`https://datatracker.ietf.org/doc/html/rfc7583`)

## 1. Overview and Formal Timing Model

DNSSEC key rollovers fail operationally when a zone removes an old `DNSKEY`, `DS`, or `RRSIG` before validating resolvers worldwide have expired cached records referencing it. **RFC 7583** formalizes the exact state transitions (`Generated` -> `Published` -> `Ready` -> `Active` -> `Retired` -> `Dead` -> `Removed`) and minimum waiting intervals for both **Zone Signing Key (ZSK)** and **Key Signing Key (KSK)** rollovers, superseding informal rules of thumb with closed-form timing equations.

### Core Timing Variables

| Symbol    | Meaning                                                                                                      |
| --------- | ------------------------------------------------------------------------------------------------------------ |
| `D_prp`   | Propagation delay from primary signer to all authoritative secondary nameservers (`D_prpP` for parent zone). |
| `TTL_key` | TTL of the child zone's `DNSKEY` RRset.                                                                      |
| `TTL_sig` | Maximum TTL of any RRset signed by the ZSK (governing how long an `RRSIG` can live in caches).               |
| `TTL_ds`  | TTL of the `DS` RRset in the parent zone.                                                                    |
| `D_sgn`   | Re-signing / signature validity overlap delay (time needed to replace all signatures in the zone).           |
| `D_reg`   | Parent registry propagation delay for `DS` updates.                                                          |

## 2. ZSK Rollover Methods and Waiting Intervals

### 2.1 Pre-Publication Method (Most Common)

1. **Publish New `DNSKEY`**: Add the new ZSK to the `DNSKEY` RRset without signing zone data with it yet.
2. **Wait Publish Interval (`I_pub`)**: Wait at least `D_prp + TTL_key` so every validating resolver's cache has either fetched or expired the old `DNSKEY` RRset.
3. **Swap Active Signing**: Sign all zone RRsets with the new ZSK (dropping old ZSK `RRSIG`s).
4. **Wait Retire Interval (`I_ret`)**: Wait at least `D_sgn + D_prp + TTL_sig` so all cached `RRSIG`s created by the old ZSK have expired.
5. **Remove Old `DNSKEY`**: Safely remove the old ZSK from the `DNSKEY` RRset.

### 2.2 Double-Signature Method

Publishes the new ZSK **and** signs the entire zone with both old and new ZSKs simultaneously (nearly doubling zone/response size during the transition), waiting `D_sgn + D_prp + max(TTL_key, TTL_sig)` before removing the old ZSK and its signatures in one step.

## 3. KSK Rollover Methods

| Method           | Mechanism                                                                                                                                    | Key Wait Bound                                                                                                |
| ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| **Double-DS**    | Publish new `DS` in parent -> wait `D_reg + D_prpP + TTL_ds` -> swap `DNSKEY` in child -> wait `D_prp + TTL_key` -> remove old `DS`.         | Minimizes child `DNSKEY` response size; requires two parent `DS` interactions.                                |
| **Double-RRset** | Publish both KSKs in child `DNSKEY` -> wait `D_prp + TTL_key` -> replace `DS` in parent -> wait `D_reg + D_prpP + TTL_ds` -> remove old KSK. | Single parent `DS` swap (popular with CDS/CDNSKEY RFC 7344 automation); temporarily larger `DNSKEY` response. |

## 4. Operational Failure Modes

- **Underestimating `TTL_sig` or `D_prp`**: Removing an old ZSK before `D_sgn + D_prp + TTL_sig` elapses causes `SERVFAIL` at validating resolvers that hold a cached RRset signed by the old ZSK alongside a freshly fetched `DNSKEY` RRset missing that ZSK.
- **Algorithm Rollovers**: RFC 7583 covers same-algorithm key rollovers; changing cryptographic algorithms (for example, RSA to ECDSA P-256) requires conservative double-signing (RFC 6781) so validators never see a `DS` algorithm with no matching `RRSIG`s.

## 5. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify RFC 7583 URL (`https://datatracker.ietf.org/doc/html/rfc7583`), and confirm `I_pub`/`I_ret` timing equations and state names.
