# Research Supplement: RFC 6781 DNSSEC Operational Practices, Version 2 (E493-E495)

- **Batch**: `21513-b372` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: O. Kolkman, W. Mekking, & R. Gieben, _DNSSEC Operational Practices, Version 2_, RFC 6781 (Informational, December 2012), https://www.rfc-editor.org/info/rfc6781/

## 1. Timing Definitions and Cache Propagation

RFC 6781 frames DNSSEC zone operations around strict timing invariants so resolvers never observe mismatched keys and signatures during re-signing or rollovers:

- **Signature Validity Period**: The wall-clock interval (`inception` to `expiration`) during which an `RRSIG` is cryptographically valid.
- **Maximum / Minimum Zone TTL**: The largest and smallest TTL values across all RRs in the zone used by caching resolvers. RFC 6781 explicitly warns that the Minimum Zone TTL is **not** the same as the `SOA` `MINIMUM` field (which governs negative caching per RFC 2308).

## 2. KSK vs. ZSK Separation and Key Rollover Practice

| Key Role                   | What It Signs                                   | Parent Interaction on Rollover                                | Operational Implication                                                                                             |
| -------------------------- | ----------------------------------------------- | ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| **ZSK** (Zone Signing Key) | All zone RRsets except (or alongside) `DNSKEY`. | **None** (stays self-contained in the child zone).            | Permits shorter key effectivity periods and frequent automated rollovers without registrar/parent coordination.     |
| **KSK** (Key Signing Key)  | The zone's `DNSKEY` RRset.                      | **Required** (parent `DS` RRset must be updated in lockstep). | Longer effectivity period; typically generated offline (air-gapped or HSM-backed) to protect the delegation anchor. |

### KSK Rollover Philosophies (Non-Trust-Anchor)

RFC 6781 highlights competing operational models for rolling a KSK that is not pinned as a static trust anchor:

1. **Frequent and regular** (e.g., every few months) so that parent `DS` rollover procedures stay exercised as an operational routine rather than an untested emergency drill.
2. **Frequent but irregular**, or **event-driven**, trading lower routine coordination churn against higher risk of stale human/automation runbooks when an emergency key compromise occurs.

## 3. Cryptographic Parameter Tradeoffs

- **Key Sizing**: Keys must remain strong across their entire effectivity period (generation, publication, active signing, and cache expiration).
- **Algorithm Selection**: RFC 6781 contrasts RSA, DSA, and elliptic-curve (EC) algorithms, noting that while EC offers dramatically smaller signatures and keys (reducing UDP fragmentation), operators must weigh resolver adoption so validators lacking an algorithm do not treat the zone as insecure.
- **Offline Generation**: Long-term keys (especially KSKs) should be generated offline in an air-gapped environment or inside dedicated secure hardware (HSM).

## 4. Operational Takeaways

1. **Separate ZSK and KSK roles unless automated `CDS`/`CDNSKEY` parent sync is proven end-to-end**, keeping routine zone-signing rollovers decoupled from parent registrar latency.
2. **Wait at least one Maximum Zone TTL (plus propagation margin) between rollover phases** so cached old `RRSIG`/`DNSKEY`/`DS` records expire before retiring keys.
3. **Never confuse `SOA.MINIMUM` with the minimum RR TTL** when computing rollover timing windows.

- **Primary Source**: O. Kolkman, W. Mekking, & R. Gieben, _DNSSEC Operational Practices, Version 2_, RFC 6781 (Informational, December 2012), https://www.rfc-editor.org/info/rfc6781/
  | Key Role | What It Signs | Parent Interaction on Rollover | Operational Implication |
  | --- | --- | --- | --- |
  | **ZSK** (Zone Signing Key) | All zone RRsets except (or alongside) `DNSKEY`. | **None** (stays self-contained in the child zone). | Permits shorter key effectivity periods and frequent automated rollovers without registrar/parent coordination. |
  | **KSK** (Key Signing Key) | The zone's `DNSKEY` RRset. | **Required** (parent `DS` RRset must be updated in lockstep). | Longer effectivity period; typically generated offline (air-gapped or HSM-backed) to protect the delegation anchor. |
