# RFC 9892: Dynamic Link Exchange Protocol (DLEP) Traffic Classification Data Item

- **Status:** Proposed Standard (January 2026)
- **IETF Stream / WG / Area:** IETF / Mobile Ad-hoc Networks (MANET) WG / Routing Area (RTG)
- **Authors:** B. Cheng, D. Wiggins, L. Berger, D. Fedyk (Ed.)
- **DOI:** `10.17487/RFC9892`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9892/>
- **Related Standards:** RFC 8175 (DLEP), RFC 2474 / RFC 2475 (Diffserv), IEEE 802.1Q-2022, RFC 8651 (DLEP Pause Extension), RFC 9893 (DLEP Credit-Based Flow Control), RFC 9894 (DLEP Diffserv Aware Credit Window), RFC 9895 (DLEP IEEE 802.1Q Aware Credit Window)

## 1. Purpose and Scope

Base DLEP (RFC 8175) identifies traffic only at the DLEP destination endpoint granularity. RFC 9892 defines an extensible, reusable **Traffic Classification Data Item** (Type `29`) and a **Traffic Classification Sub-Data Item** TLV structure that allow a modem to advertise finer-grained router-to-modem flow classifiers based on data-plane headers. Two initial Sub-Data Items are defined: Diffserv (DSCP, Type `1`) and Ethernet (IEEE 802.1Q VLAN VID + PCP, Type `2`).

Traffic classification sets are identified by a modem-local 16-bit **Traffic Classification Identifier (TID)**, and individual flows within a set are identified by a modem-local 16-bit **Flow Identifier (FID)**. TIDs and FIDs have modem-local scope only and are bound to DLEP destinations by consuming extensions (such as RFC 9893's Credit Window Association Data Item).

## 2. Traffic Classification Data Item (Section 2.1)

Modems SHOULD include Traffic Classification Data Items in **Session Initialization Response Messages** when required by a negotiated extension, and MAY send new or updated classifiers in **Session Update Messages**. Multiple Traffic Classification Data Items MAY appear in a single message.

### 2.1 Wire Format

- **Data Item Type:** `29` (16-bit)
- **Length:** Variable (16-bit), octet count excluding Type and Length; MUST NOT exceed supported PDU size (multiple messages may be used if needed).
- **Traffic Classification Identifier (TID):** 16-bit unsigned integer (no ordering/sequential requirement).
- **Num SDIs:** 8-bit unsigned integer indicating the count of Sub-Data Items. A value of `0` is valid and indicates no traffic matches this TID.
- **Reserved:** 8-bit field, MUST be set to zero on send and ignored on receive.
- **Traffic Classification Sub-Data Items:** Exactly `Num SDIs` Sub-Data Items, each formatted as:
  - `Sub-Data Item Type` (16-bit, scoped within Data Item Type `29`)
  - `Length` (16-bit, octet length of `Value`)
  - `Value` (`Length` octets)

### 2.2 Router State Replacement

On receiving a Traffic Classification Data Item, a router MUST look up the TID:

- If unknown, initialize a new classification set for that TID.
- If already present, **replace** the existing set for that TID.
- In both cases, update any associated data-plane state (e.g., RFC 9893 credit window mappings).
- Parsing errors follow RFC 8175 standard Data Item error handling.

## 3. Diffserv Traffic Classification Sub-Data Item (Section 2.2)

Maps a set of IP Differentiated Services Code Points (DSCPs, RFC 2474) to a single FID.

- **Sub-Data Item Type:** `1`
- **Length:** `3 + Num DSCPs` octets (maximum `67` octets when all 64 DSCP values are listed).
- **Flow Identifier (FID):** 16-bit unsigned integer; **`0xFFFF` is reserved and MUST NOT be used**.
- **Num DSCPs:** 8-bit unsigned integer. `0` denotes a **wildcard** matching any DSCP not explicitly matched by another FID in the TID (typically for a default queue).
- **DS Field (1 octet each):** Bits `0..5` carry the 6-bit DSCP; bits `6..7` are `MBZ` (Must Be Zero on transmit).
- **Duplicate Check (Section 2.2.1):** Routers MUST validate on receipt and ensure each DS Field value appears **at most once across the entire Traffic Classification Data Item** (not just within one Sub-Data Item). Duplicate DSCPs MUST be treated as a Data Item parsing error.

## 4. Ethernet Traffic Classification Sub-Data Item (Section 2.3)

Maps an IEEE 802.1Q VLAN Identifier (VID) and list of 3-bit Priority Code Points (PCPs) to a single FID.

- **Sub-Data Item Type:** `2`
- **Length:** `4 + ceil(NumPCPs / 2)` octets (maximum `4 + 8/2 = 8` octets).
- **Flow Identifier (FID):** 16-bit unsigned integer; **`0xFFFF` is reserved and MUST NOT be used**.
- **NumPCPs:** 4-bit unsigned integer (`0..8`). `0` denotes a **wildcard** matching any PCP not explicitly matched by another FID.
- **VLAN Identifier (VID):** 12-bit unsigned integer. `0x000` indicates VID is ignored (wildcard/default); `0xFFF` is reserved; `0x001..0xFFE` identify explicit VLANs (explicit VLAN mappings match before default).
- **Priority Fields (4 bits each):** Upper 3 bits carry the PCP (`0..7`); bit 3 is `MBZ`. When `NumPCPs` is odd, a trailing 4-bit `Pad` (set to zero on send, ignored on receive) aligns the TLV to an octet boundary.
- **Duplicate Check & Precedence (Section 2.3.1):**
  - Each Priority Field value MUST appear **at most once across the entire Traffic Classification Data Item**; duplicates MUST be treated as a parsing error.
  - **Ethernet-over-Diffserv Precedence:** When a packet matches both a Diffserv Sub-Data Item (Section 2.2) and an Ethernet Sub-Data Item (Section 2.3), **Ethernet classification MUST take precedence**.

## 5. Security and IANA Considerations

- **Security (Section 4):** A spoofed DLEP peer injecting altered Traffic Classification Data Items can misclassify flows into wrong queues, inducing delay, congestion, or packet loss. Protect DLEP control sessions using RFC 8175 transport security with BCP 195 (RFC 8996 / RFC 9325) for networked deployments, or IEEE 802.1AE (MACsec) / IEEE 802.1X on Layer 2 links.
- **IANA Registrations (Section 5):**
  - DLEP `Data Item Type Values`: **`29`** (`Traffic Classification`).
  - New registry `Traffic Classification Sub-Data Item Type Values` (`1-65407` Specification Required with MANET WG / DE review; `65408-65534` Private Use): `0` Reserved, **`1`** Diffserv Traffic Classification, **`2`** Ethernet Traffic Classification, `65535` Reserved.

## 6. Conformance Checklist

- [ ] Encode/decode Data Item Type `29` with `TID`, `Num SDIs`, zeroed `Reserved`, and nested Sub-Data Item TLVs.
- [ ] Reject `FID == 0xFFFF` in Diffserv (`Type 1`) and Ethernet (`Type 2`) Sub-Data Items.
- [ ] Enforce cross-Data-Item uniqueness for DS Fields (Section 2.2.1) and Priority Fields (Section 2.3.1).
- [ ] Enforce Ethernet VID/PCP precedence over Diffserv DSCP when both match a frame.
- [ ] Handle `Num DSCPs == 0`, `NumPCPs == 0`, and `VID == 0x000` wildcards plus odd-`NumPCPs` 4-bit zero padding.
