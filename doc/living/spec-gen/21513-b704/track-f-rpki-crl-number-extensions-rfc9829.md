# Track F (F931-F933): Handling of RPKI CRL Number Extensions (RFC 9829)

- **Batch**: `21513-b704` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: [RFC 9829](https://www.rfc-editor.org/info/rfc9829/) -- _Handling of Resource Public Key Infrastructure (RPKI) Certificate Revocation List (CRL) Number Extensions_ (Proposed Standard, July 2025, IETF SIDROPS WG; J. Snijders, B. Maddison, T. Buehler; DOI `10.17487/RFC9829`; updates RFC 6487 and integrates Errata 3205)

## 1. Core Architectural Clarification (F931)

In general X.509 PKIs (RFC 5280 Section 5.2.3), Relying Parties (RPs) compare CRL Number extensions to decide which CRL supersedes another. In the RPKI, a well-formed CA manifest (RFC 9286 Section 4.2.1) lists **exactly one CRL** alongside its collision-resistant message digest in `fileList`, and monotonic ordering is already enforced by `manifestNumber`.

Consequently, RFC 9829 establishes that for any RPKI Resource Certificate there is **exactly one relevant CRL**, uniquely identified as the object that is simultaneously:

1. The target of the certificate's **CRL Distribution Points (CRLDP)** extension; and
2. Listed in the issuing CA's **current manifest `fileList`** with a matching cryptographic hash.

A resource certificate **cannot** be validated without consulting the current manifest of its issuer.

## 2. Normative Updates to RFC 6487 (F932)

| RFC 6487 Section                | Legacy Rule (Superseded)                                         | Updated Rule (RFC 9829)                                                                                                                                                                                                            |
| ------------------------------- | ---------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Section 5 (CA issuance)         | Highest `CRL Number` supersedes all other CRLs from the same CA  | CAs issue monotonically increasing `CRL Number` per RFC 5280; **RECOMMENDED** to match the `manifestNumber` of the enclosing manifest                                                                                              |
| Section 5 (CRL extensions)      | CA MUST include AKI and CRL Number; RPs MUST process both        | CA **MUST** include **exactly two** extensions (AKI and CRL Number; no others allowed). RPs **MUST** process AKI and **MUST ignore** CRL Number except checking it is non-critical and holds a non-negative integer `<= 2^159 - 1` |
| Section 7.2 (Step 5 validation) | Revocation checked against current CRL identified by CRLDP alone | Revocation checked against current CRL identified by **both** the issuer's current manifest and the certificate's CRLDP; CRL must be valid and verifiable with the same public key that verifies the certificate                   |

## 3. Security and Operational Implications (F933)

- **Replay Resistance**: Cryptographic binding of the CRL digest inside the signed CA manifest `fileList` guarantees CA intent for the active CRL and removes stale-CRL replay vectors without relying on CRL Number comparison.
- **Fragility Removal**: Ignoring CRL Number ordering in RPs eliminates spurious validation failures caused by CA CRL-number resets or desynchronization while maintaining strict X.509 v2 CRL Profile conformance (`non-critical`, `0 <= crlNumber <= 2^159 - 1`, exact two-extension profile).
- **IANA**: No IANA actions.

## 4. Verification Checklist

- [ ] Verify RPKI RP rejects any CRL with extensions other than AKI and CRL Number, or with a critical / negative / `> 2^159 - 1` CRL Number.
- [ ] Verify RPKI RP ignores CRL Number ordering and selects the CRL solely via `(issuer current manifest fileList hash + certificate CRLDP)`.
- [ ] Verify validation fails if the CRL listed in CRLDP does not match the current manifest hash or cannot be verified with the certificate's verifying public key.
- [ ] Verify CA issuance tests check monotonic `CRL Number` matching `manifestNumber` by default.

## Fleet Schedule & Drift-Governance Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (re-audited statically at `e9ba3e44b2cf` in `20270101-1904z`: Surface 2 `112/115` referenced repo paths verified across 155 rows; Surface 4 `L732–L843` matches `98/98` active cron workflows across `193` `.github/workflows/*.yml` files, with `.github/workflows/id-mark-assets.yml` registered at `L843`; `compiled_by_producer: false`).
- **Scheduled drift & docs verification workflows**: [`.github/workflows/drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`) and [`.github/workflows/code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`).
