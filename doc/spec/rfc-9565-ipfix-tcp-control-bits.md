# RFC 9565: An Update to the tcpControlBits IP Flow Information Export (IPFIX) Information Element

## Metadata

- **RFC**: 9565
- **Title**: An Update to the tcpControlBits IP Flow Information Export (IPFIX) Information Element
- **Published**: March 2024
- **Status**: Proposed Standard (IETF OPSAWG Working Group, OPS Area)
- **Author**: M. Boucadair
- **Obsoletes**: RFC 7125
- **DOI**: `10.17487/RFC9565`
- **Source**: https://www.rfc-editor.org/info/rfc9565/

## 1. Motivation and Changes from RFC 7125 (Section 1, Appendix A)

RFC 7125 revised the IPFIX `tcpControlBits` Information Element (originally defined in RFC 5102), embedding a static flag table that later became stale when the NS (Nonce Sum) bit was deprecated by RFC 8311 and RFC 9293 established the IANA "TCP Header Flags" subregistry as the authoritative reference with standardized Bit Offsets.

RFC 9565 obsoletes RFC 7125 by:

- Removing the static flag table and stale flag descriptions from the IPFIX registry entry.
- Referencing flag bits strictly by Bit Offset position and delegating authoritative definitions to the IANA "TCP Header Flags" registry (`[TCP-FLAGS]`) in Additional Information.
- Strengthening normative export language so all observed control bits -- including unassigned bits -- are exported, improving observability of legacy or anomalous traffic.
- Bumping the Information Element `Revision` to `2` and updating references to RFC 9293 and RFC 9565.

## 2. Revised `tcpControlBits` Information Element (Section 3)

| Field               | Value              |
| :------------------ | :----------------- |
| ElementID           | `6`                |
| Name                | `tcpControlBits`   |
| Abstract Data Type  | `unsigned16`       |
| Data Type Semantics | `flags`            |
| Status              | `current`          |
| Reference           | RFC 9293, RFC 9565 |
| Revision            | `2`                |

### 2.1 Encoding and Export Rules

- **Bit Aggregation**: Each TCP control bit maps to its corresponding bit in the 16-bit bit field; a bit is `1` if any observed packet in the Flow had that TCP control bit set to `1`, and `0` otherwise.
- **Data Offset Bits (Offsets 0-3)**: The most significant 4 bits of TCP header octets 12-13 encode the TCP Data Offset (header length), not flags. Exporters MUST report bits 0-3 as `0` and Collectors MUST ignore them (use `tcpHeaderLength` instead).
- **All Observed Bits Exported**: All TCP control bits -- including unassigned bits -- MUST be exported as observed.
- **Reduced-Size Encoding (RFC 7011 Section 6.2)**: When exported as a single octet, the value covers the low-order octet (bit offset positions `8` to `15`). Collectors receiving 1-octet reduced-size encoding MUST NOT assume anything about bit offset positions `4` to `7`. Exporting Processes whose Metering Process cannot observe bit offsets `4` to `7` SHOULD use reduced-size 1-octet encoding.
- **Legacy Exporter Caveat**: Earlier revisions required bit offsets `8` and `9` to be exported as zero even if observed; Collectors should not assume a `0` value in those positions means the flags never appeared in traffic.
- **Bit Indexing**: "TCP Header Flags" indexes bit offsets from MSB of octet 12 (`0`) to LSB of octet 13 (`15`), while `tcpControlBits` is encoded as a regular `unsigned16`.

### 2.2 Example (Section 4)

A Flow observing `CWR` (bit offset 8), `ACK` (bit offset 11), and `SYN` (bit offset 14) produces `tcpControlBits = 0x0092` (`00000000 10010010b`).

## 3. IANA and Security Considerations (Sections 5, 6)

- **IANA Considerations (Section 5)**: IANA updated the `tcpControlBits` entry (ElementID `6`) in the "IPFIX Information Elements" registry to match Section 3 (Revision `2`).
- **Security Considerations (Section 6)**: Misused or unassigned TCP control bits can signal anomalies such as DDoS attacks; mandating export of all observed control bits strengthens visibility without adding new IPFIX protocol security risks beyond RFC 7011.
