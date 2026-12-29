# RFC 9926: Prefix Registration for IPv6 Neighbor Discovery

- **RFC:** [RFC 9926](https://www.rfc-editor.org/info/rfc9926/)
- **DOI:** `10.17487/RFC9926`
- **Status:** Proposed Standard (IETF Standards Track, 6LO WG / Internet Area)
- **Published:** February 2026
- **Author:** P. Thubert (Ed.)
- **Updates:** RFC 4861, RFC 6550, RFC 8505, RFC 8928, RFC 9010 (and updates RFC 7400 and RFC 8929 in Sections 5 and 10)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

RFC 9926 extends RFC 8505 (Registration Extensions for IPv6 over Low-Power Wireless Personal Area Networks Neighbor Discovery) so a 6LoWPAN Node (6LN) or stub/access router can register IPv6 unicast prefixes (lengths `16..120` bits) with a 6LoWPAN Router (6LR) using unicast Neighbor Solicitation with Extended Address Registration Option (`NS(EARO)`). When the `R` flag is set (`R=1`), the 6LR can redistribute the registered prefix into routing protocols such as RPL (RFC 6550) via a prefix RPL Target Option (RTO).

Prerequisite: RFC 8505 baseline registration support.

## 2. Wire Format Changes (Sections 5, 7, 13)

### 2.1 P-Field Assignment (`P-Field = 3`, Sections 7.1, 13.1)

Assigns the final value of the 2-bit `P-Field` (RATInd) across EARO, EDAR, and RPL Target Option (RTO):

- `0`: Registration for a Unicast Address
- `1`: Registration for a Multicast Address
- `2`: Registration for an Anycast Address
- `3`: **Registration for a Unicast Prefix** (new)

### 2.2 NS(EARO) Byte Repurposing (Section 7.2)

In `NS(EARO)` (where the 8-bit `NA Status` byte is unused), RFC 9926 repurposes those 8 bits into:

- **Bit 0 (MSB) -- `F` (Forwarding Flag):** `F=1` indicates the registering node requests topologically correct source-routed forwarding (supporting BCP 38 / ingress filtering compliance).
- **Bits 1..7 -- `Prefix Length` (7-bit unsigned):** Valid range `16..120` for prefix registrations (`P-Field == 3`); value `0` represents a truncated `128` for single-address registrations.
- **Target Address (Section 4):** Carries a derived address with a non-zero Interface Identifier (IID) if the registering node owns an address in the prefix; otherwise carries the zero-padded prefix.

### 2.3 EDAR / EDAC Format (Section 7.3)

For `P-Field == 3`, the 16-byte Registered Address field in EDAR and EDAC is split into:

- **Bytes 0..14 (15 bytes):** Zero-padded IPv6 `Prefix` (up to 120 bits).
- **Byte 15:** 1 reserved bit `r` (MSB, set to 0) + 7-bit `Prefix Length` (`16..120`).

### 2.4 6CIO Capability Bit (Sections 5, 13.2)

- Registers bit `16` in the 6LoWPAN Capability Bits (6CIO, updating RFC 7400) as the **`F` bit ("Registration for prefixes supported")**.
- Corrects bit `9` description to `"AP-ND Enabled (A bit)"`.

## 3. State Maintenance, Merging, and RPL Redistribution (Sections 6, 7.4, 8)

- **State keying:**
  - 6LR maintains registration state keyed by `(IPv6 prefix, prefix length, ROVR)`.
  - 6LBR maintains registration state keyed by `(IPv6 prefix, ROVR)`.
- **Multi-origin & overlap rules:**
  - Multiple originators with distinct ROVRs may register the same prefix simultaneously.
  - Overlapping prefixes of different lengths are resolved by standard longest-prefix match (LPM).
- **RPL Target Option (RTO) rules:**
  - RPL Path Sequence comparison applies only when both Target (prefix + length) and ROVR match.
  - When merging advertisements from multiple children/origins, the router advertises the longest remaining lifetime and substitutes its own ROVR.
- **Asynchronous refresh:** Supports asynchronous `NA(EARO)` "Registration Refresh Request" with a default 10-second fast-sequence deduplication window.

## 4. AP-ND, Backbone Proxy, and Backward Compatibility (Sections 9, 10, 12)

- **AP-ND for shared prefixes (Section 9, updating RFC 8928):** When multiple nodes share ownership of a prefix under Address Protected Neighbor Discovery, a shared prefix keypair/ROVR is pre-provisioned into the 6LBR (or discovered via IPAM / DHCPv6 snooping) and the authorized registering nodes.
- **Backbone Router Proxy (Section 10, updating RFC 8929):** A 6LBR acting as a backbone proxy MUST preserve the exact `P-Field`, `Prefix`, and `Prefix Length` across proxy operations.
- **Legacy 6LBR interoperability (Section 12.1):** Because legacy 6LBRs unaware of prefix registrations may return a Duplicate status in EDAC when multiple nodes register the same prefix, a 6LR MUST ignore Duplicate EDAC status for `P-Field == 3` prefix registrations.
