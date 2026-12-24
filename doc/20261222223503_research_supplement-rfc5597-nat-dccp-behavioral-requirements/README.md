# Research Supplement: RFC 5597 (BCP 150) -- NAT Behavioral Requirements for DCCP

- Batch: `21513-b556` (Track B, items `B739-B741`)
- Tracking: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Sources:
  - IETF RFC 5597 / BCP 150 (Best Current Practice, September 2009, R. Denis-Courmont, BEHAVE WG): `https://www.rfc-editor.org/info/rfc5597/`
  - BCP 150 Subseries Index: `https://www.rfc-editor.org/info/bcp150/`
  - RFC Editor Congestion Control Index: `https://www.rfc-editor.org/subjects/congestion-control/`

## 1. Scope and Applicability

RFC 5597 (BCP 150) defines Best Current Practice behavioral requirements for Network Address Translators (NATs) that choose to translate Datagram Congestion Control Protocol (DCCP) traffic. It explicitly notes that generic IP-header-only translation is insufficient for DCCP because DCCP carries transport ports, pseudo-header checksums, connection state, and Service Codes that NATs must handle cleanly without breaking end-to-end congestion control or peer-to-peer traversal.

## 2. Connection Initiation and Simultaneous-Open (`DCCP-Listen`)

RFC 5597 aligns with RFC 5596 (DCCP Simultaneous-Open Technique):

- **Session Identification**: NATs may track DCCP sessions using `(address, port, Service Code)` tuples established during connection initiation.
- **Unsolicited Inbound `DCCP-Listen` Handling**: When an inbound `DCCP-Listen` packet arrives for an externally initiated or simultaneous-open flow, if the NAT subsequently receives and translates a matching outbound `DCCP-Request` packet during the waiting interval, the NAT **MUST** silently drop the original unsolicited inbound `DCCP-Listen` packet rather than forwarding stale handshake state.
- **Idle Timeouts and `TIMEWAIT`**: A NAT implementing session timeouts may be configured with shorter idle timeouts where appropriate; behavior for `DCCP-Reset` packets or `TIMEWAIT` state is left unspecified in RFC 5597.

## 3. Core Normative NAT Requirements (`REQ-7` through `REQ-10`)

RFC 5597 reiterates and adapts BEHAVE NAT rules (alongside RFC 5508 for ICMP) specifically for DCCP:

1. **No Port Overloading (`REQ-7`)**: A NAT **MUST NOT** use "Port overloading" port-assignment behavior for DCCP, ensuring distinct internal flows do not collide on a single external port mapping.
2. **Hairpinning (`REQ-8`)**: A NAT **MUST** support hairpinning for DCCP, and its hairpinning behavior **MUST** be of type **"External source IP address and port"** so two internal endpoints behind the same NAT can communicate using their external mapped addresses.
3. **ICMP Translation (`REQ-9`)**: If a NAT translates DCCP, it **SHOULD** translate ICMP Destination Unreachable (Type 3) messages (critical for Path MTU Discovery and unreachable-port signaling).
4. **ICMP Must Not Tear Down Mappings (`REQ-10`)**: Receipt of any ICMP message **MUST NOT** terminate the NAT mapping or DCCP connection for which the ICMP message was generated, preventing off-path ICMP spoofing or transient errors from killing active sessions.

## 4. DCCP-Specific Constraints (Partial Checksums and Service Codes)

- **Partial Checksum Coverage (Section 8.1)**: DCCP permits partial checksum coverage (CsCov) for loss-tolerant media applications. RFC 5597 prohibits NATs from altering Checksum Coverage in transit because changing CsCov violates the receiver's integrity assumptions and causes unpredictable application behavior.
- **Service Codes (Section 8.2)** and **ALGs (Section 6)**: Because DCCP is loss-tolerant and carries application-level Service Codes, NATs should preserve Service Codes transparently and avoid intrusive Application-Level Gateways (ALGs) that rewrite payloads unnecessarily.

## 5. Engineering Relevance for `developing-today/code`

- **NAT Traversal and Edge Telemetry**: Any custom UDP/DCCP-like transport or mesh overlay in `fleet` or `super` should assume deployed middleboxes may lack RFC 5597 compliance (requiring UDP encapsulation per RFC 6773 as fallback) while designing our own gateways/firewalls to satisfy `REQ-7` through `REQ-10` (no port overloading, external-address hairpinning, non-destructive ICMP handling).
