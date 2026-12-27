# RFC 10038: Distributing the Segment Routing over IPv6 (SRv6) Locator Using DHCPv6

## Metadata

- **Document:** RFC 10038
- **Title:** Distributing the Segment Routing over IPv6 (SRv6) Locator Using DHCPv6
- **Status:** Proposed Standard (IETF Standards Track, SPRING Working Group, Routing Area)
- **Published:** August 2026
- **DOI:** `10.17487/RFC10038`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10038/
- **Authors:** W. Cheng (Ed., China Mobile), R. Han, C. Lin (Ed., New H3C), D. Voyer (Cisco), G. Zhang
- **Key Normative References:** RFC 7227, RFC 8168, RFC 8200, RFC 8402, RFC 8665, RFC 8754, RFC 8986, RFC 8987, RFC 9350, RFC 9352, RFC 9513, RFC 9800, RFC 9915 (STD 102, DHCPv6)

## 1. Scope and Problem Statement

RFC 10038 specifies DHCPv6 options and procedures for dynamically allocating Segment Routing over IPv6 (SRv6) Locators and their associated Segment Identifier (SID) structure parameters from a DHCPv6 server to an SRv6-capable node acting as a DHCPv6 client. In large-scale SRv6 deployments (such as access, metro, and edge networks), manual per-node configuration of SRv6 Locators and Flex-Algorithm locator blocks increases operational overhead and configuration drift. Reusing DHCPv6 (RFC 9915) enables automated locator provisioning, lifecycle renewal, and route advertisement into the underlying IGP.

## 2. DHCPv6 Option Formats and IANA Allocations

RFC 10038 registers two new DHCPv6 options and one new DHCPv6 status code in the IANA Dynamic Host Configuration Protocol for IPv6 (DHCPv6) Parameters registry:

| Registry     | Code  | Name                     | Client ORO | Singleton |
| ------------ | ----- | ------------------------ | ---------- | --------- |
| Option Codes | `149` | `OPTION_IA_SRV6_LOCATOR` | No         | No        |
| Option Codes | `150` | `OPTION_IALOCATOR`       | No         | No        |
| Status Codes | `23`  | `NoSRv6LocatorAvail`     | N/A        | N/A       |

### 2.1 OPTION_IA_SRV6_LOCATOR (Option Code 149)

`OPTION_IA_SRV6_LOCATOR` carries an Identity Association for SRv6 Locators between a DHCPv6 client and server in `Solicit`, `Advertise`, `Request`, `Reply`, `Renew`, `Release`, and `Rebind` messages.

- **Option-Code (16 bits):** `149`.
- **Option-Len (16 bits):** `12 + len(IA_SRV6_LOCATOR-Options)`.
- **IAID (32 bits):** Client-selected unique identifier within a separate namespace independent of `IA_NA`, `IA_TA`, and `IA_PD`.
- **T1 (32 bits):** Renewal time in seconds. Client sets `T1 = 0` in requests; server ignores client-supplied values. Recommended server value is `0.5 * shortest preferred-lifetime`.
- **T2 (32 bits):** Rebinding time in seconds. Client sets `T2 = 0` in requests; server ignores client-supplied values. Recommended server value is `0.8 * shortest preferred-lifetime`.
- **IA_SRV6_LOCATOR-Options (variable):** Encapsulated options, including zero or more `OPTION_IALOCATOR` options and/or `OPTION_STATUS_CODE`.

**Timer Validation Rule:** If a client receives an `OPTION_IA_SRV6_LOCATOR` with `T1 > T2` and `T2 > 0`, the client MUST discard the `OPTION_IA_SRV6_LOCATOR` option and process the remainder of the message as though it were absent.

### 2.2 OPTION_IALOCATOR (Option Code 150)

`OPTION_IALOCATOR` specifies an individual SRv6 Locator prefix, its lifetimes, its IGP Algorithm, and its SID structure lengths. It MUST appear encapsulated ONLY within `IA_SRV6_LOCATOR-Options`.

- **Option-Code (16 bits):** `150`.
- **Option-Len (16 bits):** `16 + len(SRv6-Locator) + len(IALocator-Options)`.
- **Preferred-lifetime (32 bits):** Preferred lifetime in seconds (`0xffffffff` indicates infinity).
- **Valid-lifetime (32 bits):** Valid lifetime in seconds (`0xffffffff` indicates infinity).
- **Algorithm (8 bits):** IGP Algorithm value from the IANA IGP Algorithm Types registry (RFC 8665 / RFC 9350 Flex-Algorithm).
- **Reserved (24 bits):** MUST be set to zero on transmission and ignored on receipt.
- **LB-Len (8 bits):** SRv6 SID Locator-Block length in bits.
- **LN-Len (8 bits):** SRv6 SID Locator-Node length in bits.
- **Fun-Len (8 bits):** SRv6 SID Function length in bits.
- **Arg-Len (8 bits):** SRv6 SID Arguments length in bits.
- **SRv6-Locator (0 to 16 octets):** The SRv6 Locator value encoded in the minimal number of octets required to hold `LOC-Len = LB-Len + LN-Len` bits, with any trailing padding bits set to zero.
- **IALocator-Options (variable):** Optional nested options associated with this locator.

### 2.3 Validation Invariants

A receiving client MUST validate every `OPTION_IALOCATOR` before installation:

1. **Lifetime Order:** If `Preferred-lifetime > Valid-lifetime`, the client MUST discard the `OPTION_IALOCATOR` option.
2. **SID Structure Bounds:** Both of the following MUST hold:
   - `LB-Len + LN-Len + Fun-Len + Arg-Len <= 128`
   - `LB-Len + LN-Len > 0`
     If either condition fails, the client MUST mark the containing `OPTION_IA_SRV6_LOCATOR` invalid and MUST NOT install the locator.
3. **Client Request Hints:** When requesting locators, a client MUST NOT send `LB-Len == 0` or `LN-Len == 0`. A client MAY send an all-zeros `SRv6-Locator` (`::`) as a prefix-length hint following RFC 8168 conventions.
4. **Order Independence:** A client MUST NOT infer service semantics or priority from the order in which multiple `OPTION_IALOCATOR` options appear in a message.

## 3. Protocol Procedures and Lifecycle

1. **Discovery and Allocation:** The client initiates a standard DHCPv6 4-message exchange (`Solicit` -> `Advertise` -> `Request` -> `Reply`) or 2-message Rapid Commit exchange carrying `OPTION_IA_SRV6_LOCATOR`. If no locator is available for assignment, the server responds with `OPTION_STATUS_CODE` set to `23` (`NoSRv6LocatorAvail`).
2. **Renewal, Rebinding, and Release:** Clients renew at `T1` via `Renew`, rebind at `T2` via `Rebind`, and return unneeded locators via `Release`, following RFC 9915 state machines.
3. **SRv6 Endpoint Behaviors:** Allocated locators support RFC 8986 SRv6 network programming behaviors as well as compressed SID (C-SID) `NEXT` and `REPLACE` flavors defined in RFC 9800, governed by the signaled `LB-Len`, `LN-Len`, `Fun-Len`, and `Arg-Len` fields.

## 4. Routing Integration (Relay and Server Behavior)

To ensure reachability of dynamically assigned SRv6 Locators across the SR domain:

- The DHCPv6 server or relay agent snooping the exchange installs a local route for each delegated SRv6 Locator pointing to the client as the next hop.
- The server or relay advertises the locator into the routing domain's IGP:
  - When `Algorithm == 0` (Shortest Path First): the locator MAY be advertised as standard IPv6 prefix reachability (or via SRv6 Locator TLVs).
  - When `Algorithm != 0` (e.g., Flex-Algorithm per RFC 9350): the advertising node MUST advertise the locator using the protocol's SRv6 Locator TLV -- IS-IS SRv6 Locator TLV (RFC 9352) or OSPFv3 SRv6 Locator LSA/TLV (RFC 9513) -- carrying the exact `Algorithm` and SID structure parameters.

## 5. Security Considerations

- **Trusted SR Domain Boundary:** Both DHCPv6 clients and servers MUST operate exclusively within a single trusted SRv6 domain. Edge interfaces MUST enforce RFC 8754 Section 5.1 ingress/egress filtering so external packets cannot inject forged SRv6 packets or spoof DHCPv6 locator requests.
- **Pool Isolation:** Operators SHOULD partition SRv6 locator address pools across DHCPv6 servers (or coordinate leases via failover/synchronization) to prevent duplicate locator allocation across distinct SRv6 nodes.
- **Message Integrity:** Standard DHCPv6 security mechanisms (RFC 9915) and L2/L3 DHCPv6-Shield filtering apply to prevent rogue servers from injecting invalid locators or malicious `Algorithm` mappings.

## 6. Conformance Checklist

- [ ] Encode/decode `OPTION_IA_SRV6_LOCATOR` (149) with separate IAID namespace and `T1`/`T2` timer checks.
- [ ] Encode/decode `OPTION_IALOCATOR` (150) only inside `IA_SRV6_LOCATOR-Options` with minimal-octet `SRv6-Locator` encoding.
- [ ] Enforce `Preferred-lifetime <= Valid-lifetime`, `LB-Len + LN-Len > 0`, and `LB-Len + LN-Len + Fun-Len + Arg-Len <= 128`.
- [ ] Handle `NoSRv6LocatorAvail` (status code 23) cleanly without crashing or looping aggressively.
- [ ] Advertise `Algorithm != 0` locators via RFC 9352 (IS-IS) or RFC 9513 (OSPFv3) SRv6 Locator TLVs.
