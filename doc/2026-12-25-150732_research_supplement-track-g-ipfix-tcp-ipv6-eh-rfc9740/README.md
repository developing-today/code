# Research Supplement: Track G (G904-G906) -- RFC 9740 IPFIX Information Elements for TCP Options and IPv6 Extension Headers

- **Batch**: `21513-b684` (`offset-producer-seat`)
- **Workstream**: Continuation target `developing-today/code #21513` (Refs #21513, #18437, #20785)
- **Primary Source**: [RFC 9740: New IPFIX Information Elements for TCP Options and IPv6 Extension Headers](https://www.rfc-editor.org/info/rfc9740/) (Proposed Standard, March 2025; M. Boucadair, B. Claise; OPSAWG)
- **Related Standards**: RFC 7011 (IPFIX Protocol), RFC 7012 (IPFIX Information Model), RFC 6313 (IPFIX Structured Data), RFC 8200 (IPv6), RFC 9293 (TCP), RFC 6994 (Shared Experimental TCP Options), RFC 8883 (ICMPv6 Header Limits)

## 1. Executive Summary

RFC 9740 deprecates the legacy `ipv6ExtensionHeaders` (IE 64) and `tcpOptions` (IE 209) IPFIX Information Elements and introduces 12 new IEs (ElementIDs `513-524`) plus a new `unsigned256` IPFIX data type (`23`) with reduced-size encoding. The new elements cover the full 0-255 range of IPv6 Extension Headers and TCP Option Kinds, preserve extension header order and repetition counts, report hardware/software parsing limits and aggregate header chain lengths, and export 2-byte and 4-byte Experiment Identifiers (ExIDs) carried in shared experimental TCP options (Kind 253 and 254).

## 2. Normative Information Elements & Data Types (G904)

### 2.1 IPv6 Extension Header IEs (Section 3, ElementIDs 513-519)

- `513` `ipv6ExtensionHeaderType` (`unsigned8`) and `514` `ipv6ExtensionHeaderCount` (`unsigned8`): single EH code and consecutive count.
- `515` `ipv6ExtensionHeadersFull` (`unsigned256`, flags): 256-bit bitmap backed by the new `IPFIX ipv6ExtensionHeaders Bits` registry (auto-mirrored whenever IANA assigns a new IPv6 EH), with Bit 0 at LSB so common headers compress to 1-2 octets via reduced-size encoding (RFC 7011 Section 6.2). MUST NOT be exported alongside `ipv6ExtensionHeaderTypeCountList`.
- `516` `ipv6ExtensionHeaderTypeCountList` (`subTemplateList`): preserves exact EH ordering and consecutive counts (e.g., Destination Options before and after a Fragment header), echoing unknown EH codes verbatim.
- `517` `ipv6ExtensionHeadersLimit` (`boolean`): `true` if full enclosed EHs were parsed; `false` if truncated by hardware/software parsing-buffer limits.
- `518` `ipv6ExtensionHeadersChainLength` (`unsigned32`, octets) and `519` `ipv6ExtensionHeaderChainLengthList` (`subTemplateList`): aggregate EH chain byte length to diagnose middlebox/router drops caused by fixed-size parsing buffers.

### 2.2 TCP Options & Shared ExID IEs (Section 4, ElementIDs 520-524)

- `520` `tcpOptionsFull` (`unsigned256`, flags): maps TCP Option Kinds `0..255` directly to bits `0..255` (LSB = Kind 0), removing the legacy `Kind <= 63` ceiling and enabling zero-table export of unknown options. When `tcpSharedOptionExID16List` or `tcpSharedOptionExID32List` is present for the same Flow, the Exporter MUST NOT set bits 253/254 in `tcpOptionsFull` so reduced-size encoding stays compact.
- `521` `tcpSharedOptionExID16` (`unsigned16`), `522` `tcpSharedOptionExID32` (`unsigned32`), `523` `tcpSharedOptionExID16List` (`basicList`), and `524` `tcpSharedOptionExID32List` (`basicList`): export observed 2-byte and 4-byte ExIDs (RFC 6994) using a locally maintained registry of valid ExIDs (Section 5).

## 3. Operational & Security Trade-Offs (G905)

- **Reduced-Size Bitmaps**: Mapping frequent low-numbered options/headers to LSBs lets `unsigned256` flags serialize in 1-2 bytes on typical flows while preserving full 256-codepoint headroom.
- **Capability Fingerprinting Risk (Section 7)**: Exporting `ipv6ExtensionHeadersLimit` and `ipv6ExtensionHeadersChainLength` can reveal hardware parser buffer limits to an unauthorized observer; collectors and exporters must protect IPFIX transport confidentiality and integrity per RFC 7011 Section 11 and RFC 7012 Section 8.

## 4. Relevance to `developing-today/code` (`pkgs/id`) (G906)

1. **Future-Proof Bitset Telemetry**: Using wide bitmaps with leading-zero stripping (RFC 7011 reduced-size encoding) lets `pkgs/id` capability and feature telemetry remain compact today without hitting 64-bit exhaustion later.
2. **Explicit Truncation Indicators**: Including a boolean completeness flag (`ipv6ExtensionHeadersLimit` pattern) whenever an inspection pipeline hits a depth or byte budget prevents downstream monitors from mistaking truncated telemetry for absent features.
3. **Order-Preserving Lists vs. Sets**: Separating unordered presence bitmaps (`*Full`) from ordered occurrence lists (`*TypeCountList`) and forbidding redundant co-export keeps diagnostic schemas both expressive and unambiguous.

## 5. Verification Notes

This research supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm that the primary RFC URL resolves, ElementIDs `513-524` and data type `23` (`unsigned256`) match RFC 9740 Section 8, and the file introduces no broken links or non-ASCII characters.
