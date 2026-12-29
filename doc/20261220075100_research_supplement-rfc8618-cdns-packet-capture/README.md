# Research Supplement: RFC 8618 -- Compacted-DNS (C-DNS): A Format for DNS Packet Capture

- **Batch**: `21513-b433` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E574-E576`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc8618/ (J. Dickinson, J. Hague, S. Dickinson, T. Manderson, J. Bond; IETF Proposed Standard, September 2019)

## 1. Purpose and Scope

RFC 8618 specifies **Compacted-DNS (C-DNS)**, a compact binary storage representation for high-volume DNS traffic captures on busy authoritative and recursive name servers. Compared to raw PCAP captures, C-DNS reduces storage footprint dramatically by pairing queries with responses, grouping items into indexed blocks, and encoding structures in CBOR (RFC 7049).

## 2. Core Data Model and Design Considerations

Per Section 4 and Section 5 of RFC 8618:

- **Query/Response (Q/R) Data Item**: The fundamental record combines a DNS Query and its matched Response into a single Q/R item. Unmatched queries (omitting response data) and unmatched responses are represented using the same structure.
- **Well-Formed vs. Malformed Messages**: A message is treated as well-formed when it has a valid 12-byte DNS header with a recognized OPCODE, consistent section counts, and fully parseable Resource Records (RRs). Wire-format bytes of malformed DNS messages can optionally be preserved alongside parsed records.
- **Block-Based Deduplication**: Multiple Q/R items are collected into **Blocks**. Repeated values within a block (IP addresses, QNAMEs, RR sets, query signatures) are abstracted into per-block tables and referenced by compact integer indexes. Because deduplication operates at block granularity, C-DNS cannot be streamed below the Block level.
- **CBOR and Integer Map Keys**: C-DNS uses CBOR with integer map keys defined in a formal CDDL schema (Appendix A) to avoid string-key bloat. Negative integer map keys (including single-byte keys `-1` through `-24`) are reserved for implementation-specific extensions without sacrificing space efficiency.

## 3. Block and Storage Parameters

Each C-DNS file carries **Block Parameters** and **Storage Parameters** (Sections 6.1--6.2) specifying:

- Sub-second timestamp resolution.
- Hints declaring which optional fields are omitted.
- Recorded OPCODEs and RR TYPEs.
- Flags indicating whether the capture is sampled or anonymized (Sections 6.2.3 and 14).
- Optional per-block traffic metadata such as counts of non-DNS packets (e.g., ICMP messages or TCP resets) directed at the server.

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm RFC 8618 URL resolves and verify CBOR/CDDL and section references against RFC 8618.
