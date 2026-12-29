# Research Supplement: RFC 9697 -- Detecting RRDP Session Desynchronization

- **Track / Cells**: Track G (`G892-G894`)
- **Batch**: `21513-b675` (`primary-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9697: Detecting RPKI Repository Delta Protocol (RRDP) Session Desynchronization](https://www.rfc-editor.org/info/rfc9697/) (DOI: [10.17487/RFC9697](https://doi.org/10.17487/RFC9697))
- **Publication Metadata**: December 2024 | Proposed Standard (updates RFC 8182) | SIDROPS WG (OPS Area) | Authors: J. Snijders, T. de Kock

## 1. Executive Scope

RFC 9697 updates the RPKI Repository Delta Protocol (RRDP, RFC 8182) to close a silent cache-divergence failure mode in Relying Party (RP) software. Under RFC 8182, an RRDP Repository Server publishes RPKI updates as a contiguous chain of immutable Delta Files indexed by `(session_id, serial)`. If a buggy or misconfigured Repository Server mutates the contents of a previously published Delta File without rotating `session_id`, RPs that fetched the earlier delta and RPs that fetched the mutated delta end up with divergent local RPKI caches while reporting the exact same `(session_id, serial)`.

## 2. Detection Mechanism (Sections 3-4)

RFC 9697 requires RPs to verify the historical immutability of Delta File hashes across successive Update Notification Files within the same `session_id`:

1. **State Recording**: When an RP processes an Update Notification File, it records the `(serial, hash)` pairs from the `<delta>` elements alongside the active `session_id`.
2. **Cross-Notification Verification**: On fetching a subsequent Update Notification File carrying the same `session_id`, the RP compares the `hash` attribute of every previously recorded `serial` still listed in the new Notification File against its stored `(serial, hash)` table.
3. **Mismatch Example**: If Notification File at serial `1774` advertised `<delta serial="1774" hash="A..."/>`, and Notification File at serial `1775` under the same `session_id` advertises `<delta serial="1774" hash="B..."/>`, the RP detects that the Repository Server violated delta immutability.

## 3. Recovery Procedure (Section 5)

When a `(serial, hash)` mismatch is detected for an active `session_id`:

- The RP **SHOULD** emit an operational warning/diagnostic log identifying the affected repository, `session_id`, and conflicting `serial`.
- The RP **SHOULD** immediately discard reliance on the incremental delta chain for that update cycle and instead download and process the latest **Snapshot File** referenced in the Update Notification File (per RFC 8182 Section 3.4.3) to re-synchronize its local RPKI cache to an authoritative baseline.

## 4. Security and Routing Impact (Section 6)

Because RRDP sessions routinely persist for months without a `session_id` reset, undetected desynchronization creates long-lived state corruption:

- **Omitted Valid Objects**: Missing newly published ROAs or ASPA objects can cause BGP routes to fall back to `NotFound` ("unknown") instead of `Valid`.
- **Retained Withdrawn Objects**: Failing to drop revoked or superseded ROAs can cause legitimate BGP announcements to be misclassified as `Invalid` under RFC 6811 (BGP Prefix Origin Validation) or ASPA validation.
- **Compound Interaction with RFC 9286 Section 6.6**: Failed-fetch caching behavior in RFC 9286 Section 6.6 can amplify or prolong stale object retention if desynchronization goes unnoticed.

## 5. Architecture Takeaways for Spec-Gen and RPKI Tooling

- **RP State Schema**: Persist a bounded map of `(session_id -> {serial: sha256_hash})` across fetch intervals; do not discard prior delta hashes once a serial has been applied.
- **Deterministic Fallback**: Treat any hash discrepancy on an existing serial as a hard trigger for full Snapshot File ingestion, accompanied by structured telemetry metrics so repository operators can identify faulty RRDP publishers.
- **Test Harness Coverage**: Include synthetic Notification File fixtures where a previously applied `serial` mutates its `hash` under an unchanged `session_id`, verifying both warning emission and Snapshot fallback.
