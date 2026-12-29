# RFC 9870: Export of UDP Options Information in IPFIX

- **Status:** Proposed Standard (October 2025)
- **Authors:** M. Boucadair (Orange), T. Reddy.K (Nokia)
- **Working Group / Area:** IETF OPSAWG, Operations and Management (OPS) Area
- **DOI:** `10.17487/RFC9870`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9870/
- **Program Tracking:** Refs #21513, Refs #18437, Refs #20785 (Track A, A946-A948)

## 1. Purpose and Design Rationale (Sections 1, 3-4)

RFC 9870 defines five new IP Flow Information Export (IPFIX, RFC 7011 / RFC 7012) Information Elements (IEs) to export observed RFC 9868 UDP Options
(carried in the UDP surplus area) on a per-Flow basis.

Because RFC 9868 partitions the 1-byte UDP Option `Kind` space into **SAFE
Options (`0-191`)** and **UNSAFE Options (`192-255`)**, RFC 9870 splits them
into separate flag bitfield IEs so IPFIX reduced-size encoding (RFC 7011
Section 6.2) can report common mandatory SAFE Options (`Kind 0-7`) in a single
octet rather than 24+ octets.

## 2. New IPFIX Information Elements (Sections 4, 7)

IANA registered five IEs in the **IPFIX Information Elements** registry:

| ElementID | Name                | Abstract Data Type       | Data Type Semantics | Scope                                                    |
| --------- | ------------------- | ------------------------ | ------------------- | -------------------------------------------------------- |
| `525`     | `udpSafeOptions`    | `unsigned256` (RFC 9740) | `flags`             | Observed SAFE UDP Options (`Kind 0-191`)                 |
| `526`     | `udpUnsafeOptions`  | `unsigned64`             | `flags`             | Observed UNSAFE UDP Options (`Kind 192-255`)             |
| `527`     | `udpExID`           | `unsigned16`             | `identifier`        | Observed 16-bit ExID in `EXP` or `UEXP`                  |
| `528`     | `udpSafeExIDList`   | `basicList` (RFC 6313)   | `list`              | List of `udpExID` values observed in `EXP` (`Kind=127`)  |
| `529`     | `udpUnsafeExIDList` | `basicList` (RFC 6313)   | `list`              | List of `udpExID` values observed in `UEXP` (`Kind=254`) |

## 3. Bit Mapping and Reduced-Size Encoding Rules (Sections 4.1-4.5, 5)

### 3.1 `udpSafeOptions` (ElementID 525)

- Bit mapping: `Kind 0` maps to the least significant bit (LSB, bit 0); `Kind
191` maps to the 65th most significant bit (bit 191).
- A bit is `1` if that SAFE option was observed at least once in the Flow, and
  `0` otherwise.
- The 64 most significant bits (bits 192-255) MUST be set to `0`.
- **Reduced-size encoding:** Exporters follow RFC 7011 Section 6.2 whenever
  fewer octets suffice (e.g., `EOL` `Kind=0` + `APC` `Kind=2` encodes in 1
  octet as `0x05`; `Kinds <= 31` as `unsigned32`; `Kinds <= 63` as `unsigned64`).
- **Interaction with `udpSafeExIDList`:** Presence of `udpSafeExIDList` takes
  precedence over setting the `EXP` (`Kind=127`) bit. To preserve reduced-size
  encoding, the Exporter MUST NOT set the `EXP` flag bit in `udpSafeOptions`
  when exporting `udpSafeExIDList` for the same Flow.

### 3.2 `udpUnsafeOptions` (ElementID 526)

- Bit mapping: `Kind 192` maps to the LSB (bit 0); `Kind 255` maps to the MSB
  (bit 63).
- Reduced-size encoding (RFC 7011 Section 6.2) applies whenever leading zero
  octets can be omitted.
- **Interaction with `udpUnsafeExIDList`:** Presence of `udpUnsafeExIDList`
  takes precedence over setting the `UEXP` (`Kind=254`) bit; the Exporter MUST
  NOT set the `UEXP` bit in `udpUnsafeOptions` when exporting
  `udpUnsafeExIDList` for the same Flow.

### 3.3 Experimental Option Lists (ElementIDs 527-529)

- `udpExID` (`527`) carries a 16-bit ExID from the IANA **TCP/UDP Experimental
  Option Experiment Identifiers (TCP/UDP ExIDs)** registry (RFC 9868 only uses
  16-bit ExIDs).
- `udpSafeExIDList` (`528`) and `udpUnsafeExIDList` (`529`) are RFC 6313
  `basicList` containers of `udpExID` (`527`) elements (each element length 2
  octets, e.g., `semantic=allOf`).

## 4. Security Considerations (Section 6)

RFC 9870 introduces no new security considerations beyond IPFIX protocol and
information model security (RFC 7011 Section 11, RFC 7012 Section 8) and UDP
Options considerations (RFC 9868).

## 5. Implementation Checklist

- [ ] Register IPFIX ElementIDs `525` (`udpSafeOptions`), `526`
      (`udpUnsafeOptions`), `527` (`udpExID`), `528` (`udpSafeExIDList`), and `529`
      (`udpUnsafeExIDList`).
- [ ] Zero the top 64 bits of `udpSafeOptions` (`unsigned256`) and apply RFC
      7011 Section 6.2 reduced-size encoding.
- [ ] Clear the `EXP` (`Kind=127`) / `UEXP` (`Kind=254`) flag bits when
      exporting `udpSafeExIDList` / `udpUnsafeExIDList` for the same Flow.
- [ ] Encode `udpSafeExIDList` and `udpUnsafeExIDList` as RFC 6313 `basicList`
      of 2-octet `udpExID` (`527`) values.
