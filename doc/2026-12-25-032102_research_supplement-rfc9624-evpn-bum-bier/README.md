# Research Supplement: RFC 9624 -- EVPN BUM Using Bit Index Explicit Replication (BIER)

- **Batch**: `21513-b660` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I871-I873`)
- **Primary Source**: IETF RFC 9624, *EVPN Broadcast, Unknown Unicast, or Multicast (BUM) Using Bit Index Explicit Replication (BIER)* (Standards Track, August 2024) -- https://www.rfc-editor.org/info/rfc9624/
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9624 specifies protocols and forwarding procedures for carrying Ethernet VPN (EVPN) Broadcast, Unknown Unicast, and Multicast (BUM) traffic over Bit Index Explicit Replication (BIER) provider tunnels. Building on the EVPN base specification (RFC 7432) and MVPN-over-BIER (RFC 8556), it eliminates per-flow multicast tree signaling in the provider core by encoding the set of egress Provider Edge (PE) nodes (BFERs) directly in BIER bitstrings.

## 2. Core Protocol Procedures

1. **Explicit Tracking via IMET and SMET Routes**:
   - Both Inclusive Multicast Ethernet Tag (IMET) and Selective Multicast Ethernet Tag (SMET) routes provide explicit tracking of interested egress PEs.
   - For an inclusive PMSI, the set of BFERs comprises the originators of all IMET routes for a Broadcast Domain (BD); for a selective PMSI, the set of BFERs comprises the originators of the corresponding SMET routes (which do not carry a PMSI Tunnel Attribute).
2. **Overlay Encapsulation Codepoints**:
   - Defines BIER payload handling for Ethernet VPN overlays including VXLAN (without IP/UDP header), NVGRE (without IP header), and GENEVE (without IP/UDP header), along with IANA-assigned IPv4 and IPv6 multicast addresses in the Local Network Control Block.
3. **Security Posture**:
   - Inherits the security boundary and threat model of EVPN (RFC 7432) and MVPN over BIER (RFC 8556), introducing no additional provider-core security surfaces beyond BIER tunnel authentication and tenant isolation.

## 3. Relevance to `developing-today/code`

- **Stateless Fanout & Explicit Bitmask Replication**: BIER's bit-indexed receiver encoding is a clean reference model for bounded-fanout group broadcast and relay multicast in `id-sync` without maintaining per-group intermediate relay tree state.

## 4. Verification & Source Notes

- Primary specification: https://www.rfc-editor.org/info/rfc9624/ (DOI: https://doi.org/10.17487/RFC9624)
- Producer status: Strictly additive documentation supplement (`compiled_by_producer: false`); verification requires integrator review and link checking.
