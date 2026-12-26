# RFC 9904: DNSSEC Cryptographic Algorithm Recommendation Update Process

- **Source:** [RFC 9904](https://www.rfc-editor.org/info/rfc9904/) (DOI: `10.17487/RFC9904`)
- **Status:** Proposed Standard (November 2025, DNSOP Working Group, OPS Area)
- **Authors:** W. Hardaker, W. Kumari
- **Relationships:** Obsoletes RFC 8624; updates RFC 9157
- **Scope:** Moves the canonical source of DNSSEC cryptographic algorithm implementation requirements and operator usage guidance from static RFCs into the IANA DNSSEC algorithm registries.

## 1. Registry Architecture and New Columns

RFC 9904 adds four recommendation columns to each of two IANA registries (separating operator deployment guidance from software implementation requirements):

1. **DNS Security Algorithm Numbers (`DNSKEY-IANA`):**
   - `Use for DNSSEC Signing` (authoritative servers)
   - `Use for DNSSEC Validation` (DNSSEC validators)
   - `Implement for DNSSEC Signing` (signing software)
   - `Implement for DNSSEC Validation` (validating resolvers)
2. **Digest Algorithms (`DS-IANA`):**
   - `Use for DNSSEC Delegation` (authoritative servers)
   - `Use for DNSSEC Validation` (DNSSEC validators)
   - `Implement for DNSSEC Delegation` (authoritative servers)
   - `Implement for DNSSEC Validation` (validating resolvers)

### Allowed Values and Registration Policy (Section 2.2)

- **`Use for` columns:** Allowed values are `MAY`, `RECOMMENDED`, `NOT RECOMMENDED`, and `MUST NOT` (`MUST` is explicitly disallowed for `Use for` columns).
- **`Implement for` columns:** Allowed values are `MAY`, `RECOMMENDED`, `MUST`, `NOT RECOMMENDED`, and `MUST NOT`.
- **Registration Procedures (RFC 8126):**
  - Adding a new entry with `MAY` across all four columns requires **Specification Required**.
  - Adding an entry with any value other than `MAY`, or changing an existing column value, requires **Standards Action**.
- **Lifecycle Expectations (Section 1.2):** Algorithms are normally introduced as `RECOMMENDED` before `MUST` and downgraded gradually (`MUST` -> `NOT RECOMMENDED`/`MAY` -> `MUST NOT`) to avoid prematurely treating signed zones as insecure.

## 2. Initial DNS Security Algorithm Numbers Values (Table 2)

| No. | Mnemonic             | Use Signing       | Use Validation | Impl Signing      | Impl Validation |
| :-- | :------------------- | :---------------- | :------------- | :---------------- | :-------------- |
| 1   | `RSAMD5`             | `MUST NOT`        | `MUST NOT`     | `MUST NOT`        | `MUST NOT`      |
| 3   | `DSA`                | `MUST NOT`        | `MUST NOT`     | `MUST NOT`        | `MUST NOT`      |
| 5   | `RSASHA1`            | `NOT RECOMMENDED` | `RECOMMENDED`  | `NOT RECOMMENDED` | `MUST`          |
| 6   | `DSA-NSEC3-SHA1`     | `MUST NOT`        | `MUST NOT`     | `MUST NOT`        | `MUST NOT`      |
| 7   | `RSASHA1-NSEC3-SHA1` | `NOT RECOMMENDED` | `RECOMMENDED`  | `NOT RECOMMENDED` | `MUST`          |
| 8   | `RSASHA256`          | `RECOMMENDED`     | `RECOMMENDED`  | `MUST`            | `MUST`          |
| 10  | `RSASHA512`          | `NOT RECOMMENDED` | `RECOMMENDED`  | `NOT RECOMMENDED` | `MUST`          |
| 12  | `ECC-GOST`           | `MUST NOT`        | `MAY`          | `MUST NOT`        | `MAY`           |
| 13  | `ECDSAP256SHA256`    | `RECOMMENDED`     | `RECOMMENDED`  | `MUST`            | `MUST`          |
| 14  | `ECDSAP384SHA384`    | `MAY`             | `RECOMMENDED`  | `MAY`             | `RECOMMENDED`   |
| 15  | `ED25519`            | `RECOMMENDED`     | `RECOMMENDED`  | `RECOMMENDED`     | `RECOMMENDED`   |
| 16  | `ED448`              | `MAY`             | `RECOMMENDED`  | `MAY`             | `RECOMMENDED`   |
| 17  | `SM2SM3`             | `MAY`             | `MAY`          | `MAY`             | `MAY`           |
| 23  | `ECC-GOST12`         | `MAY`             | `MAY`          | `MAY`             | `MAY`           |
| 253 | `PRIVATEDNS`         | `MAY`             | `MAY`          | `MAY`             | `MAY`           |
| 254 | `PRIVATEOID`         | `MAY`             | `MAY`          | `MAY`             | `MAY`           |

## 3. Initial Digest Algorithms Values (Table 3)

| Value | Description         | Use Delegation | Use Validation | Impl Delegation | Impl Validation |
| :---- | :------------------ | :------------- | :------------- | :-------------- | :-------------- |
| 0     | `NULL (CDS only)`   | `MUST NOT`     | `MUST NOT`     | `MUST NOT`      | `MUST NOT`      |
| 1     | `SHA-1`             | `MUST NOT`     | `RECOMMENDED`  | `MUST NOT`      | `MUST`          |
| 2     | `SHA-256`           | `RECOMMENDED`  | `RECOMMENDED`  | `MUST`          | `MUST`          |
| 3     | `GOST R 34.11-94`   | `MUST NOT`     | `MAY`          | `MUST NOT`      | `MAY`           |
| 4     | `SHA-384`           | `MAY`          | `RECOMMENDED`  | `MAY`           | `RECOMMENDED`   |
| 5     | `GOST R 34.11-2012` | `MAY`          | `MAY`          | `MAY`           | `MAY`           |
| 6     | `SM3`               | `MAY`          | `MAY`          | `MAY`           | `MAY`           |

IANA also marked Digest Algorithms values `128-252` as `Reserved`, values `253-254` as `Reserved for Private Use`, and deleted the obsolete `Status` column.

## 4. Operational and Security Notes

- **DS Algorithm Rollover (Section 6):** Upgrading a DS digest algorithm simultaneously with rolling to a new KSK causes DNSSEC validation failures; operators MUST upgrade the DS algorithm first before rolling the KSK (see RFC 6781 and RFC 7583).
- **Safe Deprecation (Section 5):** Retiring an algorithm too early downgrades zones signed with it to unsigned/insecure; validators should keep validating algorithms not marked `MUST NOT`.
