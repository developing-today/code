# RFC 9893: Dynamic Link Exchange Protocol (DLEP) Credit-Based Flow Control Messages and Data Items

- **Status:** Proposed Standard (January 2026)
- **IETF Stream / WG / Area:** IETF / Mobile Ad-hoc Networks (MANET) WG / Routing Area (RTG)
- **Authors:** B. Cheng, D. Wiggins, S. Ratliff, L. Berger, E. Kinzie (Ed.)
- **DOI:** `10.17487/RFC9893`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9893/>
- **Related Standards:** RFC 8175 (DLEP), RFC 9892 (DLEP Traffic Classification Data Item), RFC 9894 (DLEP Diffserv Aware Credit Window), RFC 9895 (DLEP IEEE 802.1Q Aware Credit Window), RFC 8651 (DLEP Pause Extension)

## 1. Purpose and Scope

RFC 9893 defines reusable DLEP messages and Data Items for proactive **credit-based flow control** from a router to a modem. Unlike reactive pause mechanisms (RFC 8651), a router transmits frames into a modem queue only when sufficient octet credits exist in the corresponding logical **credit window**, reducing buffer-overflow packet loss. Credits flow strictly **modem -> router** (routers never grant credits to modems).

Each credit window maps **1-to-1** to a modem-local Flow Identifier (**FID**) defined in an RFC 9892 Traffic Classification Data Item. Credit windows may be dedicated to a single destination/flow or shared across multiple destinations and flows by binding destinations to Traffic Classification Identifiers (**TIDs**).

## 2. Data-Plane Accounting Rules (Section 2.1)

- **Strict Gating:** A router MUST NOT send data traffic to a modem if no matching classifier exists (in the absence of a wildcard, unmatched packets MUST be dropped), or if the matching credit window has insufficient credits for the entire packet.
- **Octet Accounting:** Credit windows are denominated in **octets** and decremented by the full transmitted packet size **including MAC overhead** (e.g., Ethernet framing, header, and trailer). Modems map their underlying radio/link overhead into these octet credits.
- **No Data-Plane Logging:** All logging conditions specified by RFC 9893 trigger strictly from received control-plane Data Items, never per-packet data-plane events.

## 3. Credit Window Messages (Section 2.2)

Both message types are REQUIRED for any extension built on RFC 9893. **Pacing rule:** Each peer (modem or router) is permitted **at most one outstanding Credit Control Message at a time** and MUST NOT send another until it receives a Credit Control Response Message.

| Message Type                | Code | Sender & Required Contents                                                                                                                       | Required Peer Response                              |
| :-------------------------- | :--: | :----------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------- |
| **Credit Control**          | `17` | **Modem:** >=1 Credit Window Grant (`32`)<br>**Router:** >=1 Credit Window Request (`34`), SHOULD include matching Credit Window Status (`33`)   | Peer MUST reply with Credit Control Response (`18`) |
| **Credit Control Response** | `18` | **Router:** >=1 Credit Window Status (`33`)<br>**Modem:** >=1 Credit Window Grant (`32`) covering every requested window (may grant `0` credits) | None (completes transaction)                        |

## 4. Credit Window Data Items (Section 2.3)

Any Data Item parsing error or length mismatch MUST terminate the DLEP session with a Status Data Item indicating `"Invalid Data"` (RFC 8175).

### 4.1 Credit Window Initialization (Type `30`, Length `16`)

- **Fields:** `FID` (16-bit), `Reserved` (16-bit, zero), `Credit Value` (64-bit unsigned octets), `Scale` (8-bit: `0` = Bytes, `1` = KB = B/1024, `2` = MB = KB/1024, `3` = GB = MB/1024), `Credit Window Max Size` (24-bit unsigned in `Scale` units).
- **Usage:** SHOULD appear in Session Initialization Response; MAY appear in Session Update to create or resize windows. Clamps resulting credit value to `Credit Window Max Size`. When shrinking `Credit Window Max Size` (e.g., on link rate drop), the modem SHOULD keep accepting in-flight packets fitting the old max until Session Update Response arrives and SHOULD NOT grant new credits until the window drains below the new max.

### 4.2 Credit Window Association (Type `31`, Length `2`)

- **Fields:** `TID` (16-bit unsigned integer).
- **Usage:** Exactly one Credit Window Association Data Item MUST appear in every Destination Up and Destination Update Message. TIDs in different credit windows MUST NOT overlap; unknown TIDs or overlapping TIDs MUST be treated as `"Invalid Data"` session errors.

### 4.3 Credit Window Grant (Type `32`, Length `12`)

- **Fields:** `FID` (16-bit), `Reserved` (16-bit, zero), `Additional Credits` (64-bit unsigned octets; `0` means no additional credits).
- **Usage:** Carried in Destination Up, Destination Announce Response, Destination Update, Credit Control (`17`), or Credit Control Response (`18`). Credit windows are managed independently of the message's destination. Unknown FIDs SHOULD be logged and discarded. Window additions saturate at `Credit Window Max Size`. Grants outside Credit Control Response MUST trigger Credit Window Status (`33`) back to the modem (in Destination Up Response or Credit Control).

### 4.4 Credit Window Status (Type `33`, Length `12`)

- **Fields:** `FID` (16-bit), `Reserved` (16-bit, zero), `Current Credit Window Size` (64-bit unsigned octets).
- **Usage:** Sent by routers in Destination Up Response or Credit Control Response (`18`) for state synchronization. If the modem detects drift beyond in-flight data frames, it SHOULD reset the window via Credit Window Initialization (`30`) in a Session Update Message (or adjust future Grants for small differences).

### 4.5 Credit Window Request (Type `34`, Variable Length `2 * N`, min `2`)

- **Fields:** List of 16-bit `FID` values. Special value **`0xFFFF`** requests credits across **all FIDs** (making other listed FIDs redundant).
- **Usage:** Sent by routers in Credit Control (`17`). Modems MUST reply with Credit Window Grant (`32`) items (combining multiple queues when possible) and SHOULD log and ignore unknown FIDs.

## 5. Management, Security, and IANA Considerations

- **Capability Mismatch (Section 2.4):** If a modem advertises more credit windows than a router supports, the router SHOULD use a subset or MAY reset the session reporting the extension unsupported, logging the mismatch via network management.
- **Security (Section 4):** A spoofed peer injecting a Credit Window Initialization (`30`) can shrink windows to cause denial of service. Secure control traffic with RFC 8175 + BCP 195 (RFC 8996 / RFC 9325) or L2 IEEE 802.1AE / IEEE 8802-1X.
- **IANA Registrations (Section 5):**
  - DLEP `Message Type Values`: **`17`** (`Credit Control`), **`18`** (`Credit Control Response`).
  - DLEP `Data Item Type Values`: **`30`** (`Credit Window Initialization`), **`31`** (`Credit Window Association`), **`32`** (`Credit Window Grant`), **`33`** (`Credit Window Status`), **`34`** (`Credit Window Request`).

## 6. Conformance Checklist

- [ ] Enforce single outstanding Credit Control (`17`) per peer until Credit Control Response (`18`) arrives.
- [ ] Gate router transmissions strictly on matching classifier + sufficient octet credits (including MAC overhead).
- [ ] Validate fixed Data Item lengths (`30`: 16, `31`: 2, `32`: 12, `33`: 12) and `34` (`>= 2`, even); terminate session with `"Invalid Data"` on corruption or overlapping TIDs.
- [ ] Clamp initialized/granted windows to `Credit Window Max Size` (`Scale` 0..3) and support `FID == 0xFFFF` all-queue requests.
