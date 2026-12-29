# RFC 9868: Transport Options for UDP

- **Status:** Proposed Standard (October 2025)
- **Authors:** J. Touch, C. Heard (Ed.)
- **Working Group / Area:** IETF TSVWG, Web and Internet Transport (WIT) Area
- **Updates:** RFC 768
- **DOI:** `10.17487/RFC9868`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9868/
- **Program Tracking:** Refs #21513, Refs #18437, Refs #20785 (Track H, H943-H945)

## 1. Purpose and Surplus Area Model (Sections 1, 7-9, 21)

RFC 9868 updates RFC 768 (UDP) by defining transport-layer options carried in
the _surplus area_ of an IP datagram: the octets after the end of UDP user data
(`UDP Length`) and before the end of the IP transport payload (`IPv4 Total
Length - IHL * 4` or `IPv6 Payload Length - sum(extension header lengths)`).

- **Stateless and unidirectional:** UDP Options preserve UDP's stateless,
  unidirectional semantics (fragment reassembly is the only limited state).
- **Legacy equivalence:** By default, failed SAFE option checks (including OCS
  or APC failure) MUST still deliver valid UDP user data to the application
  unless explicitly overridden via socket API configuration.
- **Inapplicable transports:** Does not apply to UDP-Lite (RFC 3828), IPv6
  Jumbograms with `UDP Length == 0` (RFC 2675), or HTTP-proxied UDP (RFC 9298).

### 1.1 Option Checksum (OCS) (Sections 8-9)

The surplus area starts with optional zero alignment padding (0 or 1 byte) so
the 16-bit **Option Checksum (OCS)** begins on the first 2-byte boundary
relative to the start of the IP datagram:

- Alignment bytes before OCS MUST be zero; non-zero alignment bytes cause all
  options to be ignored and silently discarded.
- OCS is a 16-bit Internet checksum (RFC 1071) over the surplus area plus the
  surplus area length (16-bit unsigned), negating erroneous middlebox UDP
  checksums computed over the entire IP payload.
- **Normative rule:** OCS MUST be non-zero whenever the UDP header checksum is
  non-zero; OCS MAY be zero only when the UDP header checksum is also zero.
  Implementations MUST default to using a non-zero OCS.

## 2. Option Encoding and Kind Registry (Section 10, Section 26)

Options use a 1-byte `Kind` and 1-byte `Length` (except 1-byte `EOL` and `NOP`).
Options longer than 254 bytes use the extended format (`Kind`, `255`, 16-bit
`Extended Length`).

| Kind      | Length      | Name                                                | Category | Must-Support |
| --------- | ----------- | --------------------------------------------------- | -------- | ------------ |
| `0`       | `-`         | `EOL` (End of Options List)                         | SAFE     | Yes (`*`)    |
| `1`       | `-`         | `NOP` (No Operation)                                | SAFE     | Yes (`*`)    |
| `2`       | `6`         | `APC` (Additional Payload Checksum, CRC32c)         | SAFE     | Yes (`*`)    |
| `3`       | `10` / `12` | `FRAG` (Fragmentation, non-terminal / terminal)     | SAFE     | Yes (`*`)    |
| `4`       | `4`         | `MDS` (Maximum Datagram Size hint)                  | SAFE     | Yes (`*`)    |
| `5`       | `5`         | `MRDS` (Maximum Reassembled Datagram Size + segs)   | SAFE     | Yes (`*`)    |
| `6`       | `6`         | `REQ` (Echo Request, 4-byte token)                  | SAFE     | Yes (`*`)    |
| `7`       | `6`         | `RES` (Echo Response, 4-byte token)                 | SAFE     | Yes (`*`)    |
| `8`       | `10`        | `TIME` (Timestamp: 4-byte `TSval`, 4-byte `TSecr`)  | SAFE     | No           |
| `9`       | varies      | `AUTH` (Reserved for Authentication)                | SAFE     | No           |
| `10-126`  | varies      | Unassigned SAFE (IESG Approval / Standards Action)  | SAFE     | No           |
| `127`     | `>= 4`      | `EXP` (RFC 3692 SAFE Experimental + 16-bit ExID)    | SAFE     | No           |
| `128-191` | varies      | Reserved SAFE                                       | SAFE     | No           |
| `192`     | varies      | `UCMP` (Reserved for UNSAFE Compression)            | UNSAFE   | No           |
| `193`     | varies      | `UENC` (Reserved for UNSAFE Encryption)             | UNSAFE   | No           |
| `194-253` | varies      | Unassigned UNSAFE                                   | UNSAFE   | No           |
| `254`     | `>= 4`      | `UEXP` (RFC 3692 UNSAFE Experimental + 16-bit ExID) | UNSAFE   | No           |
| `255`     | varies      | Reserved UNSAFE                                     | UNSAFE   | No           |

### 2.1 Ordering, Repetition, and SAFE vs. UNSAFE Rules (Sections 10-14)

- Must-support options (other than `NOP` and `EOL`) MUST appear before other
  SAFE options; receivers MAY drop all options if this ordering is violated.
- Except `FRAG`, `NOP`, `EXP`, and `UEXP`, options SHOULD NOT repeat; if they
  do, only the first instance is processed. Duplicate `FRAG` renders the entire
  options area malformed.
- `NOP` SHOULD NOT appear more than 7 times consecutively; persistent excess
  SHOULD be logged (rate-limited) as a DoS indicator.
- All bytes after `EOL` MUST be zero on transmit; receivers that check post-EOL
  bytes and find non-zero values MUST discard the options area.
- **UNSAFE Options (`192-255`):** MUST be used only inside `FRAG` (with empty
  UDP user data, `UDP Length = 8`). Unsupported UNSAFE options MUST cause the
  receiver to terminate option processing and silently discard the reassembled
  datagram.
- `AUTH` and `UENC` MUST NOT be used concurrently.

## 3. Key Must-Support Option Semantics (Sections 11.3-11.7)

- **`APC` (`Kind=2, Len=6`):** 32-bit CRC32c (network byte order) over UDP user
  data only (excludes IP pseudoheader, UDP header, and surplus area).
- **`FRAG` (`Kind=3, Len=10` non-terminal / `Len=12` terminal):** Requires empty
  UDP user data (`UDP Length = 8`). Contains 16-bit `Frag. Start`, 32-bit
  `Identification`, 16-bit byte-granular `Frag. Offset`, and (on terminal
  `Len=12`) 16-bit `RDOS` (Reassembled Datagram Option Start). Overlapping
  fragments MUST abandon reassembly with silent discard and NO ICMP error.
  Default reassembly timeout SHOULD be `<= 2 minutes`.
- **`MDS` (`Kind=4, Len=4`):** 16-bit hint of largest unfragmented UDP packet
  receivable; MUST NOT constrain DPLPMTUD probe transmission.
- **`MRDS` (`Kind=5, Len=5`):** 16-bit `MRDS size` + 8-bit `MRDS segs`.
  Endpoints MUST support at least `2,926` bytes (IPv4) / `2,886` bytes (IPv6)
  and `MRDS segs >= 2`.
- **`REQ` (`Kind=6, Len=6`) / `RES` (`Kind=7, Len=6`):** 4-byte opaque token
  echoed by upper layers (e.g., DPLPMTUD, RFC 9869); automatic responder layers
  MUST be disabled by default.

## 4. Security and IANA Considerations (Sections 25-26)

- DTLS (RFC 9147) does not protect the UDP header or UDP Options; transport
  protection requires future `AUTH`/`UENC` or IPsec (RFC 4301).
- Receivers SHOULD limit TLV counts, pending fragments per socket pair (not
  globally shared), and logging rates to mitigate DoS attacks.
- IANA created the **User Datagram Protocol (UDP)** registry group (`UDP Option
Kind Numbers`) and renamed TCP ExIDs to the unified **TCP/UDP Experimental
  Option Experiment Identifiers (TCP/UDP ExIDs)** registry (FCFS; 16-bit ExIDs
  for UDP). New UNSAFE nicknames MUST start with `"U"`; SAFE nicknames MUST NOT.

## 5. Implementation Checklist

- [ ] Compute and validate 2-byte aligned OCS over surplus area + length; enforce
      non-zero OCS whenever UDP checksum is non-zero.
- [ ] Implement all 8 must-support options (`Kind 0-7`: `EOL`, `NOP`, `APC`,
      `FRAG`, `MDS`, `MRDS`, `REQ`, `RES`).
- [ ] Enforce `UDP Length = 8` for `FRAG` and UNSAFE options, non-overlapping
      reassembly (`<= 2 min` timeout), and minimum `MRDS` (`2926` IPv4 / `2886` IPv6,
      `segs >= 2`).
- [ ] Preserve legacy fallback delivery on failed SAFE options unless overridden
      by socket API options.
