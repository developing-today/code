# Research Supplement: RFC 4033 -- DNS Security Introduction and Requirements (DNSSEC)

- **Track / Cells**: Track E (`E433`-`E435`)
- **Batch**: `21513-b327`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [RFC 4033 -- DNS Security Introduction and Requirements (R. Arends et al., March 2005)](https://www.rfc-editor.org/info/rfc4033/)

## 1. Security Services and Non-Goals

RFC 4033 is the foundational overview of the DNS Security Extensions (DNSSEC, alongside RFC 4034 and RFC 4035). It specifies what DNSSEC provides to **security-aware resolvers**:

- **Data Origin Authentication**: Cryptographic proof that an RRset originated from the authoritative zone owner.
- **Data Integrity**: Detection of in-transit modification or cache-poisoning tampering of DNS responses.
- **Authenticated Denial of Existence**: Cryptographic proof that a queried domain name or RR type genuinely does not exist in a signed zone, using **`NSEC`** records.

Equally important are RFC 4033's explicit **non-goals**: DNSSEC does **not** provide confidentiality (DNS queries and responses remain plaintext; transport encryption requires DoT/DoH/DoQ) and does **not** protect against denial-of-service (availability) attacks.

## 2. Core DNSSEC Resource Record Types

DNSSEC introduces four core RR types to build a chain of trust from a configured trust anchor (such as the DNS root key) down to leaf zones:

| RR Type  | Role                                                                                                                 |
| :------- | :------------------------------------------------------------------------------------------------------------------- |
| `RRSIG`  | Digital signature covering an RRset, including validity inception and expiration timestamps.                         |
| `DNSKEY` | Public key published in a zone to verify `RRSIG` signatures over RRsets in that zone.                                |
| `DS`     | Delegation Signer digest published in a **parent** zone linking to a child zone's `DNSKEY`.                          |
| `NSEC`   | Next Secure record linking canonical names in a zone and listing existing RR types to authenticate negative answers. |

## 3. Resolver Roles and Validation States

RFC 4033 distinguishes between:

- **Security-Aware Stub / Recursive Resolvers**: Understand DNSSEC RR types and EDNS0 `DO` (DNSSEC OK) signaling.
- **Validating Security-Aware Resolvers**: Verify cryptographic signature chains from local trust anchors and classify answers as **Secure** (valid chain), **Insecure** (provably unsigned delegation), **Bogus** (failed signature/chain validation -- must not be returned to clients as valid), or **Indeterminate**.

## 4. Engineering Takeaways for DNS Validators

1. **Fail Closed on Bogus Chains**: A validating resolver must return `SERVFAIL` (not raw unverified data) when signature validation fails for a zone with a valid parent `DS` delegation.
2. **Separate Integrity from Confidentiality**: Pair DNSSEC validation with encrypted transports (DoT/DoH) when query privacy is required, since DNSSEC authenticates RRsets without encrypting wire traffic.
3. **Time Synchronization Dependency**: Because `RRSIG` records carry inception/expiration timestamps, validating resolvers require reasonably accurate wall-clock time to avoid rejecting valid signatures.
   | RR Type | Role |
   | :--- | :--- |
   | `RRSIG` | Digital signature covering an RRset, including validity inception and expiration timestamps. |
   | `DNSKEY` | Public key published in a zone to verify `RRSIG` signatures over RRsets in that zone. |
   | `DS` | Delegation Signer digest published in a **parent** zone linking to a child zone's `DNSKEY`. |
   | `NSEC` | Next Secure record linking canonical names in a zone and listing existing RR types to authenticate negative answers. |
