# RFC 9552: Distribution of Link-State and Traffic Engineering Information Using BGP

## Metadata

- **RFC**: 9552
- **Title**: Distribution of Link-State and Traffic Engineering Information Using BGP
- **Published**: December 2023
- **Status**: Proposed Standard (IETF IDR Working Group, Routing Area)
- **Editor**: K. Talaulikar (Ed.)
- **Obsoletes**: RFC 7752, RFC 9029
- **DOI**: `10.17487/RFC9552`
- **Source**: https://www.rfc-editor.org/info/rfc9552/

## 1. Scope and Architecture

RFC 9552 specifies a mechanism by which link-state and Traffic Engineering (TE) topology information collected from Interior Gateway Protocols (IGPs such as IS-IS and OSPF), Direct links, and Static configurations is encoded and distributed to external consumers via Multiprotocol BGP (MP-BGP). Primary consumers include Path Computation Elements (PCE, RFC 4655) and Application-Layer Traffic Optimization (ALTO, RFC 5693) servers.

### 1.1 Functional Roles (Section 3)

- **BGP-LS Producer**: Collects link-state and TE topology from IGP Link-State Databases (LSDBs) or local links and originates BGP-LS NLRIs and attributes.
- **BGP-LS Propagator**: Receives, runs the BGP decision process on, and advertises BGP-LS routes to downstream peers (e.g., Route Reflectors).
- **BGP-LS Consumer**: Unidirectional receiver of BGP-LS topology information. A Consumer MUST NOT send BGP-LS information back to a Producer or Propagator to re-originate into the network.

## 2. MP-BGP Encoding and NLRI Structure (Section 5)

BGP-LS uses dedicated Multiprotocol BGP address family identifiers and a dedicated optional, non-transitive path attribute:

| Parameter      | Value   | Description                                      |
| :------------- | :------ | :----------------------------------------------- |
| AFI            | `16388` | BGP-LS Address Family Identifier                 |
| SAFI           | `71`    | BGP-LS (standard link-state topology)            |
| SAFI           | `72`    | BGP-LS-VPN (adds an 8-octet Route Distinguisher) |
| Path Attribute | `29`    | BGP-LS Attribute (optional, non-transitive)      |

### 2.1 NLRI Types (Table 1 / Table 12)

| Type          | Name                      | Notes                                                           |
| :------------ | :------------------------ | :-------------------------------------------------------------- |
| `0`           | Reserved                  | Invalid for origination                                         |
| `1`           | Node NLRI                 | Identifies a router or pseudonode                               |
| `2`           | Link NLRI                 | Identifies a unidirectional link between local and remote nodes |
| `3`           | IPv4 Topology Prefix NLRI | Identifies an IPv4 prefix originated by a node                  |
| `4`           | IPv6 Topology Prefix NLRI | Identifies an IPv6 prefix originated by a node                  |
| `65000-65535` | Private Use               | Carries a 4-octet Private Enterprise Number (PEN)               |

Unknown NLRI types MUST be preserved and propagated as opaque data (an explicit deviation from RFC 7606 Section 5.4).

### 2.2 Protocol-IDs and Instance Identifier (Table 2 / Table 13)

Every BGP-LS NLRI includes a 1-octet Protocol-ID and an 8-octet Identifier:

- `1`: IS-IS Level 1
- `2`: IS-IS Level 2
- `3`: OSPFv2
- `4`: Direct
- `5`: Static configuration
- `6`: OSPFv3
- `200-255`: Private Use

The 8-octet `Identifier` carries the BGP-LS Instance-ID (`0` is recommended for a single topology instance). This replaces the deprecated TLV 513 (BGP-LS Identifier), and the legacy "BGP-LS Well-Known Instance-IDs" registry is closed.

### 2.3 TLV Format and Ordering Rules (Section 5.1)

All TLVs use a 2-octet Type, 2-octet unpadded Length, and variable-length Value.

- **NLRI TLVs**: MUST be strictly ordered in ascending order by Type, then by Length, and then lexicographically by Value. Any ordering violation renders the NLRI malformed and triggers NLRI discard.
- **BGP-LS Attribute TLVs**: SHOULD be ordered in ascending order by Type, but unordered attribute TLVs MUST NOT be treated as malformed.
- **Unknown or Unexpected TLVs**: MUST be preserved and propagated without modification.

## 3. Core Descriptor and Attribute TLVs (Section 9 / Table 18)

### 3.1 Node, Link, and Prefix Descriptors

- `256` **Local Node Descriptors**: Mandatory in Node, Link, and Prefix NLRIs.
- `257` **Remote Node Descriptors**: Mandatory in Link NLRIs.
- `258` **Link Local/Remote Identifiers**: 8-octet unnumbered link identifiers (required for IPv6 links instead of link-local addresses).
- `259` / `260`: IPv4 interface / neighbor address.
- `261` / `262`: IPv6 interface / neighbor address (IPv6 link-local addresses MUST NOT be used; use TLV `258` instead).
- `263` **Multi-Topology Identifier (MT-ID)**: 2-octet per topology ID.
- `264` **OSPF Route Type**: Mandatory for OSPF Prefix NLRIs (`0x1` Intra-Area through `0x6` NSSA 2).
- `265` **IP Reachability Information**: Mandatory for IPv4 and IPv6 Prefix NLRIs.

### 3.2 Node Descriptor Sub-TLVs

At most one instance per sub-TLV type is permitted inside a Local or Remote Node Descriptor:

- `512` **Autonomous System** (4 octets)
- `513` **BGP-LS Identifier** (4 octets, deprecated in favor of the 8-octet NLRI Identifier)
- `514` **OSPF Area-ID** (4 octets, mandatory for area-scoped OSPF LSAs)
- `515` **IGP Router-ID** (6 octets IS-IS non-pseudonode, 7 octets IS-IS pseudonode, 4 octets OSPF non-pseudonode, 8 octets OSPF pseudonode)

### 3.3 Node, Link, and Prefix Attribute TLVs

- **Node Attributes**: `1024` Node Flag Bits (1 octet: O, A, E, B, R, V), `1025` Opaque Node Attribute, `1026` Node Name (7-bit ASCII, max 255 octets), `1027` IS-IS Area Identifier, `1028` / `1029` IPv4 / IPv6 Router-ID of Local Node.
- **Link Attributes**: `1030` / `1031` Remote IPv4 / IPv6 Router-ID, `1088` Administrative Group, `1089` Maximum Link Bandwidth, `1090` Maximum Reservable Link Bandwidth, `1091` Unreserved Bandwidth, `1092` TE Default Metric (4 octets), `1093` Link Protection Type, `1094` MPLS Protocol Mask (1 octet: L=LDP, R=RSVP-TE; Direct and Static only), `1095` IGP Metric (1 octet IS-IS narrow, 2 octets OSPF, 3 octets IS-IS wide), `1096` Shared Risk Link Group (4*n octets), `1097` Opaque Link Attribute, `1098` Link Name.
- **Prefix Attributes**: `1152` IGP Flags (1 octet: D, N, L, P), `1153` IGP Route Tag (4*n octets), `1154` IGP Extended Route Tag (8*n octets), `1155` Prefix Metric (4 octets), `1156` OSPF Forwarding Address (4 or 16 octets), `1157` Opaque Prefix Attribute.

## 4. Operational, Fault Management, and IANA Requirements (Sections 5.9, 7, 8)

- **Message Size and Error Handling**: Implementations SHOULD support BGP Extended Messages (RFC 8654, exceeding 4096 octets) to accommodate large BGP-LS Attributes; otherwise apply Attribute Discard per RFC 7606.
- **Rate Limiting and Topology Scaling**: Default maximum origination rate is 200 updates per second. Dedicated BGP Route Reflectors are recommended to isolate BGP-LS churn from forwarding-plane BGP routes.
- **Reachability Withdrawal (Section 5.9)**: Producers MUST withdraw BGP-LS NLRIs associated with IGP nodes that become unreachable in the IGP Shortest Path First (SPF) calculation.
- **Security Controls (Section 8.2.6)**: Producers and Propagators SHOULD drop inbound BGP-LS UPDATE messages received from Consumer-only peers to prevent topology injection.
- **IANA Registries (Section 7)**: Consolidates and updates registries under "Expert Review" (incorporating RFC 9029), introduces dedicated flag registries, and renames the main TLV registry to "BGP-LS NLRI and Attribute TLVs" (`0-255` Reserved, `256-64999` Expert Review, `65000-65535` Private Use).
