# RFC 9927: Fixing the C-Flag in the Extended Address Registration Option (EARO)

- **RFC:** [RFC 9927](https://www.rfc-editor.org/info/rfc9927/)
- **DOI:** `10.17487/RFC9927`
- **Status:** Proposed Standard (IETF Standards Track, 6LO WG / Internet Area)
- **Published:** February 2026
- **Authors:** P. Thubert, A. Rashid (Politecnico di Bari)
- **Updates:** RFC 8928
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Problem Statement

RFC 8928 (Address Protected Neighbor Discovery for Low-Power and Lossy Networks, AP-ND) defined the `C-flag` in the Extended Address Registration Option (EARO) flags byte to indicate that the Registration Ownership Verifier (ROVR) field contains a Crypto-ID usable for ownership proof challenges. However:

1. RFC 8928 placed the `C-flag` at **bit 3** of the EARO flags byte without registering it with IANA.
2. RFC 9685 subsequently registered the 2-bit `P-Field` (Registration Address Type Indicator / RATInd) with IANA at **bits 2..3**, creating a direct wire-level bit collision on bit 3.
3. RFC 8928 also inconsistently expanded EARO as "Enhanced Address Registration Option" instead of "Extended Address Registration Option".

## 2. Normative Wire Fix (Section 3)

RFC 9927 updates RFC 8928 to reposition the `C-flag` from bit 3 to **bit 1** of the 8-bit EARO flags field (`Option Type = 33`):

```
Bit:   0   1   2   3   4   5   6   7
     +---+---+-------+-------+---+---+
     | r | C |   P   |   I   | R | T |
     +---+---+-------+-------+---+---+
```

- **Bit 0 (`r`):** Reserved (zero).
- **Bit 1 (`C`):** **C-Flag** -- `1` indicates ROVR carries a Crypto-ID per RFC 8928.
- **Bits 2..3 (`P`):** 2-bit `P-Field` (RATInd: 0=Unicast, 1=Multicast, 2=Anycast, 3=Unicast Prefix per RFC 9685 and RFC 9926).
- **Bits 4..5 (`I`):** 2-bit `I-Field` (opaque/TID indicator).
- **Bit 6 (`R`):** Reachability / routing registration flag.
- **Bit 7 (`T`):** TID present flag (must be `1` for EARO).

This repositioned flags byte applies identically to both:

- **`NS(EARO)` (Figure 1):** Bits 16..23 carry `F` (1-bit Forwarding Flag) + `Prefix Length` (7 bits) per RFC 9926.
- **`NA(EARO)` (Figure 2):** Bits 16..23 carry 2 reserved bits `r` + 6-bit `Status`.

### Terminology Fix

Updates all occurrences in RFC 8928 from "Enhanced Address Registration Option" to **"Extended Address Registration Option (EARO)"**.

## 3. Operational, Security, and IANA Considerations (Sections 4-6)

- **Backward Compatibility (Section 4):** Moving `C-flag` from bit 3 to bit 1 is a non-backward-compatible wire change. No transition mechanism is specified because no known implementations or deployments of RFC 8928 existed at publication time.
- **Security Considerations (Section 5):** Introduces no new security considerations beyond RFC 8928 and RFC 8505; resolves ambiguity that could otherwise misinterpret `P-Field` values (`1` or `3`) as a Crypto-ID assertion.
- **IANA Considerations (Section 6):** Updated the "Address Registration Option Flags" registry entry for **bit 1 (`C-Flag`)** to reference RFC 9927 alongside RFC 8928.
