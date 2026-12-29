# RFC 9764: Bidirectional Forwarding Detection (BFD) Encapsulated in Large Packets (Track H, H910-H912)

- **Batch:** `21513-b689` (Track H: `H910`, `H911`, `H912`)
- **Primary Source:** RFC 9764, _Bidirectional Forwarding Detection (BFD) Encapsulated in Large Packets_ (J. Haas, A. Fu, IETF BFD WG, April 2025, Proposed Standard) - https://www.rfc-editor.org/info/rfc9764/
- **Issue References:** Refs #21513, Refs #18437, Refs #20785

## 1. Protocol Mechanism and `bfd.PaddedPduSize` (H910)

RFC 9764 enables Asynchronous-mode BFD (RFC 5880) -- including multihop BFD (RFC 5883) and Seamless BFD (S-BFD, RFC 7880) -- to verify not only path reachability but also that the Path MTU meets a minimum threshold without altering the BFD Control packet format.

### 1.1 Normative State Variable and Wire Rules (Section 3)

- **New BFD state variable:** `bfd.PaddedPduSize` (bytes).
- **Padding size:** Increases the encapsulating transport protocol payload size (e.g., UDP payload) to `bfd.PaddedPduSize`.
- **Minimum bound:** MUST NOT be smaller than `24` or `26` bytes (the minimum BFD Control packet lengths per RFC 5880 Section 6.8.6). If configured smaller than the session's minimum BFD packet size, the session minimum is used.
- **Zero-fill requirement:** Additional padding bytes MUST be set to zero on transmit (preventing uninitialized memory leakage, Section 6).
- **Receiver behavior:** The receiver SHOULD NOT validate the contents of the additional padding payload; per RFC 5880 Section 6.8.6, BFD Control length only needs to be `<=` encapsulating transport payload length.
- **IPv4 DF bit:** When using IPv4 encapsulation (RFC 791 Section 2.3), the **Don't Fragment (DF)** bit MUST be set so oversized packets are dropped rather than silently fragmented.

## 2. Deployment, MTU Detection, and Load-Balancing Behavior (H911)

### 2.1 Interoperability and State Transitions (Sections 4.1-4.4)

| Scenario                                                                          | Expected BFD Session Behavior                                                                                                                             |
| :-------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Peer cannot accept or improperly rejects padded BFD Control packets               | Equivalent to packet loss; if enabled on an `Up` session, session transitions to `Down`.                                                                  |
| Multiple BFD clients request different `bfd.PaddedPduSize` for the same endpoints | Implementation SHOULD select the **largest** `bfd.PaddedPduSize` among configured sessions so every dependent application's MTU requirement is satisfied. |
| Bidirectional Path MTU verification                                               | `bfd.PaddedPduSize` must be configured on **both** endpoints; asymmetric link MTUs are supported by setting distinct values per side.                     |
| Path MTU drops below configured `bfd.PaddedPduSize`                               | Padded packets are dropped and the `Up` BFD session transitions to `Down`.                                                                                |
| Path MTU increases above configured `bfd.PaddedPduSize`                           | Session stays `Up` unaffected (mechanism checks minimum acceptable MTU only).                                                                             |

### 2.2 ECMP and LAG Limitations (Section 4.5)

- Standard multihop BFD has no general mechanism to exercise every member link in an ECMP group; BFD packets may hash onto healthy members while another member has a misconfigured MTU and drops traffic.
- Single-hop LAG member verification is addressed separately by RFC 7130.

## 3. YANG Data Model, Security, and IANA Registrations (H912)

### 3.1 `ietf-bfd-large` YANG Module (Section 5, NMDA RFC 8342)

- **Module:** `ietf-bfd-large@2025-04-04.yang`
- **Namespace:** `urn:ietf:params:xml:ns:yang:ietf-bfd-large` (`prefix bfdl`, IANA `YANG Module Names` + `IETF XML` `ns` subregistry)
- **Feature:** `feature padding` -- gates all padded-PDU configuration (`if-feature "padding"`).
- **Typedef:** `padded-pdu-size` (`uint16`, range `24..65535`, units `bytes`).
- **Grouping:** `bfd-large-common` containing `leaf pdu-size` (`type padded-pdu-size`, default: no additional padding).
- **Augmentations (4 RFC 9314 session types):**
  1. Single-hop IP: `/rt:routing/rt:control-plane-protocols/rt:control-plane-protocol/bfd:bfd/bfd-ip-sh:ip-sh/bfd-ip-sh:sessions/bfd-ip-sh:session`
  2. Multihop IP: `/rt:routing/rt:control-plane-protocols/rt:control-plane-protocol/bfd:bfd/bfd-ip-mh:ip-mh/bfd-ip-mh:session-groups/bfd-ip-mh:session-group`
  3. LAG: `/rt:routing/rt:control-plane-protocols/rt:control-plane-protocol/bfd:bfd/bfd-lag:lag/bfd-lag:sessions/bfd-lag:session`
  4. MPLS: `/rt:routing/rt:control-plane-protocols/rt:control-plane-protocol/bfd:bfd/bfd-mpls:mpls/bfd-mpls:session-groups/bfd-mpls:session-group`

### 3.2 Security Considerations and Conformance Assertions (Section 6)

- NETCONF/RESTCONF access MUST use mutually authenticated secure transport (SSH/TLS/QUIC) with NACM (RFC 8341) protecting writable `pdu-size`, because raising `pdu-size` on an `Up` session can tear down all dependent BFD clients.
- On-path attackers selectively dropping large packets can force BFD sessions `Down`.
- **Verification assertions:**
  - Encoder zero-fills every padding byte beyond the BFD Control PDU and sets IPv4 DF = 1.
  - Multi-client session arbiter chooses `max(bfd.PaddedPduSize)` across clients sharing endpoints.
  - Receiver accepts padded packets where `bfd_length <= udp_payload_length` without rejecting non-zero padding bytes.
  - YANG validator enforces `24..65535` range and `padding` feature gate across all 4 augmented paths.
