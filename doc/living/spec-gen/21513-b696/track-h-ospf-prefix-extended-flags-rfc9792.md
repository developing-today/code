# RFC 9792: Prefix Flag Extension for OSPFv2 and OSPFv3

- **Track / Cells:** Track H (`H919-H921`), Batch `21513-b696`
- **Primary Source:** [RFC 9792](https://www.rfc-editor.org/info/rfc9792/) (R. Chen, D. Zhao, P. Psenak, K. Talaulikar, L. Gong; IETF LSR WG; June 2025; Proposed Standard)
- **Refs:** `#21513`, `#18437`, `#20785`

## 1. Problem Statement and Motivation

OSPF advertises prefix properties in an 8-bit fixed-size prefix flag field:

- **OSPFv3:** `Prefix Options` (Appendix A.4.1.1 of RFC 5340) -- all 8 bits are already assigned in the IANA `OSPFv3 Prefix Options (8 bits)` registry.
- **OSPFv2:** `Flags` field of the OSPFv2 Extended Prefix TLV (Section 2.1 of RFC 7684) -- only 5 bits remained unassigned at RFC 9792 publication in the IANA `OSPFv2 Extended Prefix TLV Flags` registry.

RFC 9792 resolves flag exhaustion by defining a variable-length **Prefix Extended Flags sub-TLV** for both OSPFv2 and OSPFv3 while leaving existing fixed-size prefix flag advertisement and processing unchanged.

## 2. Wire Format and Encoding Rules (Section 2)

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|             Type              |            Length             |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                                                               |
//             Prefix Extended Flags (Variable)                //
|                                                               |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

- **Type (2 octets):** `11` for OSPFv2; `37` for OSPFv3.
- **Length (2 octets):** Length of the `Prefix Extended Flags` value field in octets.
  - MUST be a multiple of 4 octets (`Length % 4 == 0`).
  - If `Length` is not a multiple of 4 octets, the enclosing Link State Advertisement (LSA) is malformed and MUST be ignored.
- **Prefix Extended Flags (Variable, 4-octet blocks):**
  - Bits are numbered sequentially starting from bit `0` as the most significant bit (MSB) of the first 32-bit block.
  - Additional 4-octet blocks continue bit numbering seamlessly (e.g., MSB of octet 5 in an 8-octet field is bit `32`).
  - Unassigned bits MUST be set to `0` on transmission and MUST be ignored on receipt.
  - **Minimal-Length Encoding:** Implementations MUST limit sub-TLV length to signal only blocks containing bits set to `1`. Defined flags beyond the transmitted length MUST be treated as `0`.

## 3. Parent TLVs and Multi-Instance Handling

- **OSPFv2:** Carried as a sub-TLV of the **OSPFv2 Extended Prefix TLV** (RFC 7684). Future OSPFv2 prefix flags SHOULD exhaust unused bits in the fixed 8-bit `Flags` field of RFC 7684 before allocating bits in the OSPFv2 Prefix Extended Flags sub-TLV.
- **OSPFv3:** Carried as a sub-TLV of four OSPFv3 Extended-LSA TLVs:
  1. `Inter-Area-Prefix TLV` (RFC 8362 Section 3.4)
  2. `External-Prefix TLV` (RFC 8362 Section 3.6)
  3. `Intra-Area-Prefix TLV` (RFC 8362 Section 3.7)
  4. `SRv6 Locator TLV` (RFC 9513)
- **Duplicate Sub-TLV Rule:** If multiple instances of the Prefix Extended Flags sub-TLV appear within the same parent TLV, an implementation MUST process only the **first** occurrence and MUST ignore all subsequent instances, logging errors subject to rate limiting.

## 4. Backward Compatibility and Security (Sections 3 and 5)

- Routers that do not recognize Type `11` (OSPFv2) or Type `37` (OSPFv3) ignore the sub-TLV under standard unknown sub-TLV rules (RFC 3630 Section 2.3.2; RFC 8362 Section 6.3).
- No changes to the OSPFv2 (RFC 7684 Section 5) or OSPFv3 (RFC 8362 Section 7) security models.

## 5. IANA Allocations and Registries (Section 4)

| Protocol | Registry                            | Allocation / Policy    | Details                                                                        |
| :------- | :---------------------------------- | :--------------------- | :----------------------------------------------------------------------------- |
| OSPFv2   | OSPFv2 Extended Prefix TLV Sub-TLVs | Type `11`              | `OSPFv2 Prefix Extended Flags` (RFC 9792)                                      |
| OSPFv2   | OSPFv2 Prefix Extended Flags (new)  | IETF Review (RFC 8126) | Bits `0-31` initially Unassigned; IANA appends 32-bit blocks on exhaustion     |
| OSPFv3   | OSPFv3 Extended-LSA Sub-TLVs        | Type `37`, L2BM `X`    | `OSPFv3 Prefix Extended Flags` (RFC 9792)                                      |
| OSPFv3   | OSPFv3 Prefix Extended Flags (new)  | IETF Review (RFC 8126) | Bits `0-31` initially Unassigned; supports single-bit or multi-bit state flags |

## 6. Conformance Checklist for Deterministic Parsers

1. Reject the enclosing LSA whenever `Length % 4 != 0` on Type `11` (OSPFv2) or Type `37` (OSPFv3).
2. Zero-extend missing trailing 4-octet blocks when querying bit `N >= Length * 8`.
3. Retain only the first sub-TLV instance per parent TLV and rate-limit duplicate logs.
4. Preserve bit-0-as-MSB network byte order across 32-bit block boundaries (`byte_idx = bit // 8`, `mask = 0x80 >> (bit % 8)`).
5. Enforce parent-TLV scoping (OSPFv2 Extended Prefix TLV; OSPFv3 Intra-Area-Prefix, Inter-Area-Prefix, External-Prefix, and SRv6 Locator TLVs).
