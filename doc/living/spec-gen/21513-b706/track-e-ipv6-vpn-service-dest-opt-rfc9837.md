# Track E (E934-E936): The IPv6 VPN Service Destination Option (RFC 9837)

- **Batch**: `21513-b706` (`offset-producer-seat`)
- **Primary Source**: [RFC 9837](https://www.rfc-editor.org/info/rfc9837/) (_The IPv6 VPN Service Destination Option_, Experimental, August 2025, IETF 6MAN; R. Bonica, X. Li, A. Farrel, Y. Kamite, L. Jalil)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## E934: Wire Encoding and Header Placement Contract

RFC 9837 defines an experimental IPv6 Destination Option (RFC 8200) -- the **VPN Service Option** -- that carries 32-bit VPN forwarding-context identification directly inside an IPv6 tunnel header without requiring MPLS labels, per-VPN IPv6 addresses on an egress PE, or a fixed control plane:

- **Option Type**: `0x5E` (`01011110`, RFC 3692-style experimental code point). High two bits `01` mandate packet discard if unrecognized by the destination node; bit 3 (`0`) marks Option Data immutable in transit; low five bits `11110` select the experimental Destination Option code point.
- **Opt Data Len**: MUST be `4` (4 octets, excluding Option Type and Opt Data Len).
- **Option Data**: 32-bit VPN service identifier selecting a FIB entry on the egress PE to forward decapsulated customer data to a CE. If no matching FIB entry exists, the egress PE discards the packet.
- **Strict Header Placement**: Exactly one VPN Service Option MAY appear in the Destination Options header that immediately precedes the upper-layer (customer) payload header (`Next Header` identifies the customer protocol). It MUST NOT appear in any other extension header; if encountered elsewhere, the receiver MUST NOT recognize it and MUST discard per the `01` high-order bits.

## E935: Forwarding Plane, Control Plane, and Security Boundaries

- **Encapsulation**: The ingress PE prepends an IPv6 header (`Version = 6`, source/destination PE addresses chosen per RFC 6724) and the Destination Options header immediately before the customer payload. Intermediate routers along the delivery path do not process the option.
- **Control Plane Agnosticism**: Egress PE FIB entries may be populated via CLI, controller protocols (PCEP RFC 5440 or NETCONF RFC 6241), or routing protocols (extensions out of scope).
- **Mandatory Anti-Impersonation Controls**:
  - **Global Internet**: The PE-to-PE tunnel MUST be cryptographically protected with IPv6 AH (RFC 4302) or IPv6 ESP (RFC 4303).
  - **Limited Domain**: All domain-edge nodes MUST enforce ACLs discarding external packets that contain a VPN Service Option and a destination IPv6 address inside the limited domain. Both mechanisms are noted as fail-open and require explicit operator configuration.

## E936: Deployment Safeguards and Experimental Evaluation Criteria

- **Default-Off Requirement**: Because `0x5E` is an experimental code point subject to collision with other experiments, option processing MUST be disabled by default and enabled only via explicit configuration.
- **Operational Caveats and Metrics**: Networks that drop IPv6 Destination Options impede transit. RFC 9837 requests published experimental results within one year covering incremental deployment effort, ACL security cost/effectiveness, FIB population mechanisms, scale, multi-vendor interoperability, and OAM tooling (`PING`, `TRACEROUTE`, Wireshark, `tcpdump`). No IANA actions are taken.

## Schedule Registry Cross-Reference

Recurring schedule ownership and drift governance are tracked in [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (verified at `ba0a28095dcd`; Surface 4 currently lists 98 of 99 scheduled workflows in `.github/workflows/`):

- [`drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`): scheduled at `17 8 * * *` (UTC) with `workflow_dispatch`.
- [`code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`): triggered on `push` to `main`, scheduled at `17 7 * * *` (UTC), and `workflow_dispatch`.
- [`id-docs.yml`](../../../../.github/workflows/id-docs.yml) (`name: id docs`): triggered on `pull_request`, `push` to `main`, scheduled at `17 7 * * *` (UTC), and `workflow_dispatch`.
