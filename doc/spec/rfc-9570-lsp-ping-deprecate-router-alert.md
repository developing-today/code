# RFC 9570: Deprecating the Use of Router Alert in LSP Ping

## Metadata

- **RFC**: 9570
- **Title**: Deprecating the Use of Router Alert in LSP Ping
- **Published**: May 2024
- **Status**: Proposed Standard (IETF MPLS Working Group, Routing Area)
- **Authors**: K. Kompella, R. Bonica, G. Mirsky (Ed.)
- **Updates**: RFC 8029
- **DOI**: `10.17487/RFC9570`
- **Source**: https://www.rfc-editor.org/info/rfc9570/

## 1. Motivation and Scope (Sections 1-3)

RFC 8029 (LSP Ping) required encapsulating MPLS echo request messages -- and MPLS echo reply messages when Reply Mode 3 was selected -- in IP headers carrying the IP Router Alert Option (RAO: IPv4 option value `0x0` per RFC 2113, or IPv6 Hop-by-Hop RAO value `69` per RFC 7506). In operational deployments, RAO was unnecessary because loopback destination addressing and IP TTL/Hop Limit = `1` already prevent leaking beyond the egress LSR, and RFC 6398 documented security risks of RAO outside controlled administrative domains.

RFC 9570 updates RFC 8029 to retire RAO from LSP Ping and explains the reclassification of **RFC 7506** as **Historic**.

## 2. Normative Updates to RFC 8029 (Sections 2, 4, 5)

- **Section 4.3 (MPLS Echo Request RAO)**: Replaces `MUST be set` with: the Router Alert IP Option of value `0x0` (IPv4) or value `69` (IPv6) **MUST NOT** be set in the IP header.
- **Section 2.2 (Incoming RAO Handling)**: Replaced in full: LSP Ping implementations **SHOULD ignore** RAO options when they arrive on incoming MPLS echo request and MPLS echo reply messages (preserving backwards compatibility with legacy senders).
- **Section 4.5 (Reply Mode 3 Removal)**: Removes Reply Mode `3` ("Reply via an IPv4/IPv6 UDP packet with Router Alert") and its associated requirement to set IP RAO or the MPLS Router Alert label (`1`, RFC 3032) on replies.
- **Section 2.1 (IPv6 Destination Address)**:
  - For IPv4, `127/8` remains the loopback destination range (RFC 1122 / RFC 1812).
  - For IPv6, the standardized IPv6 loopback address **`::1/128` SHOULD** be used (RFC 4291); senders **MAY** still select from `0:0:0:0:0:FFFF:7F00/104` for backwards compatibility.
  - To exercise ECMP paths, senders **SHOULD** use entropy sources other than the IP destination address, such as the MPLS Entropy Label (RFC 6790) or IPv6 Flow Label (RFC 6438).

## 3. IANA and Security Considerations (Sections 6, 7)

- **IANA Deprecations (Section 6)**:
  - Marks IPv6 RAO value `69` ("MPLS OAM") in the "IPv6 Router Alert Option Values" registry as **DEPRECATED**.
  - Marks Reply Mode `3` ("Reply via an IPv4/IPv6 UDP packet with Router Alert") in "Multiprotocol Label Switching (MPLS) Label Switched Paths (LSPs) Ping Parameters" as **DEPRECATED**.
- **Security Considerations (Section 7)**: Removing RAO reduces control-plane exposure outside controlled domains, and adopting `::1/128` provides standardized, well-defined loopback behavior for IPv6 LSP Ping.
