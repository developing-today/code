# RFC 9906: Deprecate Usage of ECC-GOST within DNSSEC

- **Source:** [RFC 9906](https://www.rfc-editor.org/info/rfc9906/) (DOI: `10.17487/RFC9906`)
- **Status:** Proposed Standard (November 2025, DNSOP Working Group, OPS Area)
- **Authors:** W. Hardaker, W. Kumari
- **Relationships:** Updates RFC 5933 (Historic); updates IANA registries structured by RFC 9904
- **Scope:** Fully retires `GOST R 34.10-2001` (`ECC-GOST`, algorithm 12) and `GOST R 34.11-94` (digest 3) across both signing/delegation and validation in DNSSEC.

## 1. Background

`GOST R 34.10-2001` and `GOST R 34.11-94` (originally defined for DNSSEC in Historic RFC 5933) were deprecated by Rosstandart in August 2012 and superseded by `GOST 34.10-2012` and `GOST 34.11-2012` (documented for DNSSEC in RFC 9558, whose requirement levels remain unchanged by RFC 9906).

## 2. Normative Requirements (Section 2)

1. **Digest Algorithm (`GOST R 34.11-94`, Value 3):**
   - MUST NOT be used when creating DS records.
   - Validating resolvers MUST treat `GOST R 34.11-94` DS records as insecure; if no other accepted DS records exist, DNS records below the delegation point MUST be treated as insecure.
2. **Signature Algorithm (`GOST R 34.10-2001` / `ECC-GOST`, Number 12):**
   - MUST NOT be used when creating DNSKEY and RRSIG records.
   - Validating resolvers MUST treat RRSIG records created from `ECC-GOST` DNSKEY records as unsupported algorithms; if no other RRSIG records of accepted algorithms are available, the associated RRsets MUST be treated as insecure.

## 3. IANA Registry Updates (Section 5)

Both entries are set to **`MUST NOT` across all four columns** and annotated `(DEPRECATED)` with reference to `[RFC5933]`, Historic reclassification, and `RFC 9906`:

| Registry                         | ID                | Description                      | Use Sign/Deleg | Use Valid  | Impl Sign/Deleg | Impl Valid |
| :------------------------------- | :---------------- | :------------------------------- | :------------- | :--------- | :-------------- | :--------- |
| `DNS Security Algorithm Numbers` | `12` (`ECC-GOST`) | `GOST R 34.10-2001 (DEPRECATED)` | `MUST NOT`     | `MUST NOT` | `MUST NOT`      | `MUST NOT` |
| `Digest Algorithms`              | `3`               | `GOST R 34.11-94 (DEPRECATED)`   | `MUST NOT`     | `MUST NOT` | `MUST NOT`      | `MUST NOT` |

## 4. Operational Guidance (Section 4)

- Zone operators still using `ECC-GOST` should migrate to currently supported algorithms.
- DNS registries should reject client uploads and publication of `ECC-GOST`-based DS records so zones remain validatable by conforming DNSSEC resolvers.
