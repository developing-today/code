# RFC 10090: BGP Usage for Software-Defined WAN (SD-WAN) Overlay Networks

- **Document:** RFC 10090 (Informational, November 2026)
- **Authors:** L. Dunbar, A. Sajassi, J. Drake, B. Najem, S. Hares
- **Working Group / Area:** BGP Enabled ServiceS (BESS) / Routing Area (RTG)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10090/
- **DOI:** https://doi.org/10.17487/RFC10090
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 10090 describes how a logically centralized BGP control plane -- combining an SD-WAN controller and a BGP Route Reflector (`RR`, RFC 4456) -- distributes edge reachability, WAN port attributes, IPsec Security Association (SA) parameters, and underlay path metadata across a single-administrative-domain SD-WAN overlay. The architecture aligns with MEF 70.2 and Mplify 119 SD-WAN service definitions, while wire-level BGP protocol extensions are specified separately in `draft-ietf-idr-sdwan-edge-discovery`.

## 2. Three Core SD-WAN Deployment Scenarios (Section 3)

| Scenario                                | Underlay Mix                                    | Encryption Model                                                        | Encapsulation Notes                                                                          |
| --------------------------------------- | ----------------------------------------------- | ----------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| Homogeneous Encrypted SD-WAN (Sec 3.2)  | Private and/or public WANs                      | All inter-edge client traffic encrypted over IPsec SAs                  | Inner GRE or VXLAN carries VPN ID inside ESP (IP protocol 50)                                |
| Differential Encrypted SD-WAN (Sec 3.3) | Hybrid private VPN + public Internet            | Private VPN unencrypted; public Internet encrypted via IPsec SA         | Supports asymmetric per-direction underlay selection                                         |
| Private VPN PE-Based SD-WAN (Sec 3.4)   | Existing MPLS L3VPN/EVPN PEs + Internet offload | Internet-offloaded traffic encrypted via IPsec tunnel or transport mode | MPLS-in-IP or MPLS-in-GRE (RFC 4023) inside IPsec; NAT-T UDP 4500, IKE UDP 500, ESP proto 50 |

### 2.1 Homogeneous Encrypted SD-WAN (Section 3.2)

Every inter-edge packet traverses an IPsec SA regardless of whether the selected underlay is a private MPLS circuit or broadband Internet. An inner tunnel header (GRE or VXLAN) carries the tenant or segment VPN identifier inside ESP (protocol 50), decoupling overlay segmentation from underlay addressing.

### 2.2 Differential Encrypted SD-WAN (Section 3.3)

Edges connect to both trusted private VPN underlays and untrusted public Internet circuits. Traffic steered onto the private VPN bypasses IPsec overhead, whereas traffic steered onto the public Internet is encapsulated in an IPsec SA. Forward and reverse directions of a flow may traverse different underlays based on real-time SLA policy.

### 2.3 Private VPN PE-Based SD-WAN (Section 3.4)

Service-provider MPLS L3VPN or EVPN Provider Edge (PE) routers augment their private backbone with Internet-facing WAN ports to offload excess or lower-priority traffic. Existing MPLS service labels are preserved by carrying MPLS-in-IP or MPLS-in-GRE (RFC 4023) over IPsec (supporting NAT Traversal on UDP 4500, IKE on UDP 500, and ESP protocol 50).

## 3. BGP Control-Plane Mechanics (Sections 4-5)

### 3.1 Segmentation and Flow-Based Topologies

- Edges isolate tenant/application domains using VRFs and BGP Route Targets (RFC 4360, RFC 4364, RFC 4659).
- Selective Route Target import/export enables per-flow overlay topologies without separate physical networks (for example, a strict hub-and-spoke tree for Point-of-Sale terminals alongside a full mesh for branch-to-branch voice and collaboration).

### 3.2 Dual-UPDATE Decoupling and Recursive Resolution

In Differential Encrypted SD-WAN, client prefix reachability is decoupled from underlay/IPsec tunnel state using two distinct BGP UPDATE types:

1. **UPDATE 1 (Client Prefixes):** Advertises site client prefixes with BGP next-hop set to the advertising edge's loopback address.
2. **UPDATE 2 (Underlay and IPsec Attributes):** Advertises WAN port endpoints, underlay SLA metadata, and IPsec SA parameters via the BGP Tunnel Encapsulation Attribute (RFC 9012) combined with Color extended communities, using the edge's loopback address as NLRI.

Receiving edges perform recursive next-hop resolution from UPDATE 1's loopback next-hop to UPDATE 2's tunnel/color entries, allowing underlay IPsec parameters or WAN port liveness to change without re-advertising every client prefix.

### 3.3 Protected Edge-to-RR Sessions and Peer Authorization

- Every BGP session between an SD-WAN edge and the Route Reflector MUST run over a protected transport channel (such as IPsec or TLS).
- Because the RR enforces centralized authorization and only reflects routes between authorized peers, edges can reduce or eliminate full-mesh per-peer IKEv2 authentication overhead while maintaining domain-wide trust boundaries.

## 4. Security Considerations (Section 7)

- **Centralized RR blast radius:** Compromising the Route Reflector or its route-policy configuration can redirect or blackhole overlay traffic across the entire SD-WAN domain. Operators MUST audit RR policies rigorously and harden RR control-plane access.
- **Mandatory control-plane encryption:** All edge-to-RR BGP sessions MUST be encrypted and mutually authenticated.
- **Internet-facing WAN port hardening:** Operators MUST apply strict ACLs and anti-DDoS rate limiting on public Internet WAN ports (restricting exposed ports to required IPsec/IKE/NAT-T endpoints).
- **Control-plane isolation:** SD-WAN edges MUST NEVER learn BGP control-plane routes from untrusted public Internet WAN ports.

## 5. IANA Considerations (Section 9)

RFC 10090 is an Informational architecture and usage document and requires **no IANA actions**.
