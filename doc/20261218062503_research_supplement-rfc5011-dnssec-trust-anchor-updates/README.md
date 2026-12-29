# RFC 5011 (STD 74) -- Automated Updates of DNSSEC Trust Anchors

- **Track / Cells**: Track E (`E442`, `E443`, `E444`)
- **Batch**: `21513-b334` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc5011/
- **Author**: M. StJohns (Internet Standard / STD 74, September 2007)

## 1. Threat Model and Revocation Bit

RFC 5011 enables validating DNSSEC resolvers to track trust-anchor rollovers automatically without manual operator intervention while resisting single-key compromise attacks.

- **Explicit revocation bit**: A compromised trust anchor key `B` must not be able to silently evict an uncompromised key `A` merely by omitting `A` from a signed `DNSKEY` RRSet. Instead, removing a trust anchor requires publishing the key with its DNSKEY revocation bit set and signing the RRSet with the revoked key itself.
- **Add hold-down guard**: When a new `DNSKEY` (with SEP and Zone Key bits set) appears in a validated `DNSKEY` RRSet signed by an existing trust anchor, the resolver waits through an add hold-down period and must observe at least two validated `DNSKEY` RRSets containing the new key before promoting it to `VALID`. If all keys that initially validated the pending key are revoked before the timer expires, the resolver aborts acceptance and resets the timer.

## 2. Hold-Down Timers and Normative State Machine

- **Remove hold-down time**: Fixed at **30 days** as a key-management bookkeeping parameter; operators should keep a revoked `DNSKEY` published in the RRSet for at least the remove hold-down period before dropping it.
- **Normative state table (Section 4)**: Tracks each trust-point key from `Start` through `AddPend`, `Valid`, `Missing`, `Revoked`, and `Removed` based on active-refresh polling events, timer expirations, and revocation observations.

## 3. Operational Rollover Procedure (Section 6)

1. Generate the new key pair, publish its `DNSKEY` with SEP and Zone Key bits set, and sign the RRSet with the existing active trust anchor.
2. Wait for resolvers' active refresh timers and add hold-down periods to promote the standby key to `Valid`.
3. During rollover or compromise recovery, set the revocation bit on the retiring key, sign the RRSet with both the retiring and new active keys, and retain the revoked record in the RRSet for at least the 30-day remove hold-down window.
