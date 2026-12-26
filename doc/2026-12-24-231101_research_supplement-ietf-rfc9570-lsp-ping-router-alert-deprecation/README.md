# RFC 9570: Deprecating the Use of Router Alert in LSP Ping

## Primary Source

- **Standard**: IETF RFC 9570 (Proposed Standard, May 2024)
- **Authors**: K. Kompella, R. Bonica, G. Mirsky
- **Canonical Reference**: https://www.rfc-editor.org/info/rfc9570/
- **Updates / Reclassifications**: Updates RFC 8029 (Detecting Multiprotocol Label Switched Data-Plane Failures); reclassifies RFC 7506 as Historic

## Scope and Purpose

RFC 9570 deprecates the use of the IPv4 and IPv6 Router Alert IP Options (RAO) in MPLS Label Switched Path (LSP) Ping echo request and echo reply messages. Router Alert options force slow-path punt processing across transit routers and introduce denial-of-service vectors, while providing no functional benefit over existing MPLS OAM mechanisms.

## Normative Changes to RFC 8029

### 1. Prohibition of Router Alert Options

- **IPv4 Router Alert Option (`0x0`, RFC 2113)**: Implementations MUST NOT set the IPv4 Router Alert option in the IP header of MPLS echo request or echo reply packets.
- **IPv6 Router Alert Option (`69`, RFC 7506)**: Implementations MUST NOT set the IPv6 Router Alert option (value 69, MPLS OAM) in the IPv6 Hop-by-Hop Options header of MPLS echo request or echo reply packets.

### 2. IANA Registry Deprecations

- **IPv6 Router Alert Option Values**: Value `69` ("MPLS OAM", originally assigned by RFC 7506) is marked Deprecated in the IANA registry, and RFC 7506 is reclassified to Historic status.
- **LSP Ping Reply Modes**: Reply Mode `3` ("Reply via an IPv4/IPv6 UDP packet with Router Alert") is marked Deprecated in the IANA MPLS LSP Ping Parameters registry.

### 3. Safe Packet Termination Mechanisms

Instead of relying on Router Alert options to prevent MPLS echo packets from escaping the MPLS domain or being forwarded beyond the intended egress LSR, RFC 9570 affirms reliance on:

- **Loopback Destination Addresses**: Using `127/8` for IPv4 or `::1/128` (and IPv4-mapped `::ffff:127.0.0.0/104`) for IPv6 destination addresses in echo requests so packets are never routed externally.
- **TTL / Hop Limit = 1**: Setting the IP TTL (IPv4) or Hop Limit (IPv6) to `1` to guarantee local exception handling and prevent packet leakage.

## Operational and Security Impact

- **Control-Plane Protection**: Eliminating Router Alert from LSP Ping allows operators to filter or rate-limit Router Alert traffic at network boundaries without breaking MPLS OAM monitoring.
- **Interoperability**: Legacy nodes sending Reply Mode 3 should be migrated to standard UDP reply modes (such as Reply Mode 2: "Reply via an IPv4/IPv6 UDP packet") or control-channel replies.
