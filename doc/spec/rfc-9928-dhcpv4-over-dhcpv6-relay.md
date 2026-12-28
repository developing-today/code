# RFC 9928: DHCPv4 over DHCPv6 with Relay Agent Support

- **RFC:** [RFC 9928](https://www.rfc-editor.org/info/rfc9928/)
- **DOI:** `10.17487/RFC9928`
- **Status:** Proposed Standard (IETF Standards Track, DHC WG / Internet Area)
- **Published:** March 2026
- **Authors:** C. Porfiri (Ericsson), S. Krishnan (Cisco), J. Arkko (Ericsson), M. Kuehlewind (Ericsson)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Applicability

RFC 7341 defines DHCPv4-over-DHCPv6 (DHCP 4o6) transport for provisioning IPv4 addresses across IPv6-only networks, but requires DHCP 4o6 client support on every host. RFC 9928 enables legacy IPv4-only hosts (that cannot run an RFC 7341 client) to obtain IPv4 configuration from a DHCP 4o6 server by placing encapsulation and decapsulation in an intermediate **DHCPv4-over-DHCPv6 Relay Agent (4o6RA)** such as a switch or router.

- No new wire protocols or DHCPv6 server extensions are defined; DHCPv6 servers compliant with RFC 7341 require no additional changes.
- Legacy DHCPv4 clients remain unaware that they are served via DHCP 4o6.

## 2. 4o6RA Operation (Section 3)

The 4o6RA acts as a DHCP 4o6 client with respect to RFC 7341 (Section 5 prerequisites and configuration apply):

1. **Bootstrap:** On a suitable IPv6 interface, the 4o6RA acts as a DHCPv6 client (RFC 9915), locates a DHCPv6 server/relay, and requests the DHCP 4o6 Server Address option via the Option Request option before using DHCP 4o6 transport.
2. **Client-to-Server Encapsulation:** Upon receiving a DHCPv4 request from a legacy DHCPv4 client, the 4o6RA creates a `DHCPV4-QUERY` message (RFC 7341 Section 6) encapsulating the DHCPv4 message.
3. **Server-to-Client Decapsulation:** Upon receiving `DHCPV4-RESPONSE`, the 4o6RA inspects it for the DHCPv4 message option:
   - If the option is missing or `DHCPV4-RESPONSE` is malformed, it MUST be discarded.
   - If present and valid, the 4o6RA MUST extract and forward the encapsulated DHCPv4 response to the requesting DHCPv4 client.
4. **L2 Relay & Intermediate Relays:** Layer 2 Relay Agents receiving `DHCPV4-QUERY` or `DHCPV4-RESPONSE` MUST handle them per RFC 6221 Section 6. Intermediate relays follow RFC 7341 Section 10.

## 3. Topology Discovery and LDRA Co-Location (Section 3.2)

Per RFC 7969, DHCPv4 only populates `giaddr` at the first relay, whereas DHCPv6 relays chain `link-address` and `Interface-ID` options across the full path. Placing a standalone 4o6RA at the IPv6 edge hides the Layer 2 network topology from upstream DHCPv6 relays.

- **Recommended Architecture:** Combine **4o6RA** back-to-back with a **Lightweight DHCPv6 Relay Agent (LDRA, RFC 6221)** on the same device, using an internal mechanism (format out of scope) to pass interface identity from 4o6RA to LDRA so outgoing `DHCPV4-QUERY` messages carry the `Interface-ID` option (RFC 6221 Section 5.3.2).
- **Co-located CPE Exception:** If the same node (e.g., CPE) hosts both the 4o6RA and the DHCP 4o6 server, a standalone 4o6RA may suffice.

## 4. Deployment, Security, IANA, and 3GPP Use Case

- **Traffic Steering (Section 4):** Because clients are unaware of 4o6RA, deployments must ensure all DHCPv4 broadcast and unicast messages to and from clients traverse a 4o6RA (by central placement or NAT with the 4o6RA address for unicast).
- **Security Considerations (Section 5):** All RFC 7341 Section 12 security considerations apply and must be enforced by the 4o6RA. Placing a legacy client on the same L2 scope as an uncoordinated DHCPv4 server is a deployment error that can create inconsistent state, not a new protocol vulnerability.
- **IANA Considerations (Section 6):** No IANA actions.
- **Example Use Case (Appendix A):** Topology discovery for legacy IPv4-only Radio Units (RUs) connected to Baseband Units (BBUs) across a Layer 2 switched fronthaul network in a 3GPP RAN, where switches implement 4o6RA + LDRA so the BBU/DHCP server can map each RU to its physical cell/sector cabling.
