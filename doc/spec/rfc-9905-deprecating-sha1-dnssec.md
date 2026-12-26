# RFC 9905: Deprecating the Use of SHA-1 in DNSSEC Signature Algorithms

- **Source:** [RFC 9905](https://www.rfc-editor.org/info/rfc9905/) (DOI: `10.17487/RFC9905`)
- **Status:** Proposed Standard (November 2025, DNSOP Working Group, OPS Area)
- **Authors:** W. Hardaker, W. Kumari
- **Relationships:** Updates RFC 4034 and RFC 5155; updates IANA registries structured by RFC 9904
- **Scope:** Prohibits creating new DNSKEY, RRSIG, and DS records using `RSASHA1` (5) and `RSASHA1-NSEC3-SHA1` (7) while preserving validator implementation support during transition.

## 1. Normative Requirements (Section 2)

1. **Delegation Signer (DS) Records:**
   - `RSASHA1` (RFC 4034) and `RSASHA1-NSEC3-SHA1` (RFC 5155) MUST NOT be used when creating DS records.
   - Operators of validating resolvers MUST treat `RSASHA1` and `RSASHA1-NSEC3-SHA1` DS records as insecure; if no other accepted DS records exist, DNS records below the delegation point MUST be treated as insecure.
2. **DNSKEY and RRSIG Records:**
   - `RSASHA1` and `RSASHA1-NSEC3-SHA1` MUST NOT be used when creating DNSKEY and RRSIG records.
   - **Validator Implementations:** Validating resolver implementations (RFC 9499 Section 10) MUST continue to support validation using these algorithms while legacy domains remain active.
   - **Validator Operators:** Operators of validating resolvers MUST treat `RSASHA1` and `RSASHA1-NSEC3-SHA1` as unsupported, rendering responses insecure if they cannot be validated by other supported algorithms.

## 2. IANA Registry Updates (Section 5)

### Digest Algorithms Registry (`DS-IANA`)

| Value | Description | Use Delegation | Use Validation | Impl Delegation | Impl Validation |
| :---- | :---------- | :------------- | :------------- | :-------------- | :-------------- |
| `1`   | `SHA-1`     | `MUST NOT`     | `RECOMMENDED`  | `MUST NOT`      | `MUST`          |

### DNS Security Algorithm Numbers Registry (`DNSKEY-IANA`)

| Number | Mnemonic             | Zone Signing | Trans. Sec. | Use Signing | Use Validation | Impl Signing      | Impl Validation |
| :----- | :------------------- | :----------- | :---------- | :---------- | :------------- | :---------------- | :-------------- |
| `5`    | `RSASHA1`            | `Y`          | `Y`         | `MUST NOT`  | `RECOMMENDED`  | `NOT RECOMMENDED` | `MUST`          |
| `7`    | `RSASHA1-NSEC3-SHA1` | `Y`          | `Y`         | `MUST NOT`  | `RECOMMENDED`  | `NOT RECOMMENDED` | `MUST`          |

## 3. Operational and Security Considerations (Sections 3-4)

- **Immediate Migration:** Zone owners still using SHA-1-based DNSSEC signing or DS algorithms should migrate immediately to stronger `RECOMMENDED` algorithms (such as `ECDSAP256SHA256`, `ED25519`, or `RSASHA256` with `SHA-256` DS digests).
- **OS Crypto Policy Caveat:** Because some operating systems and crypto libraries have removed SHA-1 validation, operators needing to satisfy the unchanged `Use for DNSSEC Validation` (`RECOMMENDED`) and `Implement for DNSSEC Validation` (`MUST`) columns may need custom builds or explicit crypto-policy configuration.
