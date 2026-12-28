# RFC 9665: Service Registration Protocol for DNS-Based Service Discovery

## Metadata

- **RFC**: [RFC 9665](https://www.rfc-editor.org/info/rfc9665/)
- **Title**: Service Registration Protocol for DNS-Based Service Discovery
- **Status**: Proposed Standard (Internet Standards Track)
- **Published**: June 2025
- **Authors**: T. Lemon, S. Cheshire
- **Working Group**: Extensions for Scalable DNS Service Discovery (DNSSD), Internet Area (INT)
- **DOI**: `https://doi.org/10.17487/RFC9665`
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Overview and Scope

RFC 9665 specifies the Service Registration Protocol (SRP) for DNS-Based Service Discovery (DNS-SD, RFC 6763), enabling hosts and constrained devices to register and maintain services in authoritative DNS zones using unicast DNS Update (RFC 2136) messages without relying on Multicast DNS (mDNS, RFC 6762). SRP eliminates the multi-roundtrip prerequisite negotiation of general DNS Update by defining implicit server-side validation rules, pairs registrations with First Come, First Served (FCFS) Naming authenticated via SIG(0) (RFC 2931, RFC 3007), and enforces bounded lifetimes via the EDNS(0) Update Lease option (RFC 9664).

SRP is designed for networks where multicast is inefficient, unscalable, or power-prohibitive (such as IEEE 802.11 Wi-Fi and IEEE 802.15.4 Constrained-Node Networks, RFC 7228). Because FCFS Naming authenticates continuity of origin rather than establishing administrative trust, SRP strictly restricts the set of resource record (RR) types and relationships permitted in an update; arbitrary zone records such as SOA, MX, or CNAME are forbidden.

## 2. Protocol Variants and Registrar Discovery

SRP defines two requester profiles tailored to network capabilities:

| Variant                                  | Registration Domain                                                                             | Registrar Discovery                                                                                                                              | Transport & Spoofing Defense                                                                                                                                                             |
| :--------------------------------------- | :---------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Full-Featured Hosts (Section 3.1.1)      | Configured manually or via DNS-SD Domain Enumeration (`r._dns-sd._udp`, RFC 6763 Section 11)    | Find closest enclosing zone apex via SOA queries (RFC 8765 Section 6.1), then query `_dnssd-srp._tcp.<zone>` or `_dnssd-srp-tls._tcp.<zone>` SRV | TCP required; TLS (`_dnssd-srp-tls._tcp`) SHOULD be used when available (Opportunistic Privacy, RFC 7858); MUST NOT accept TCP Fast Open (RFC 7413) unless ingress spoofing is prevented |
| Constrained Hosts / CNNs (Section 3.1.2) | Special-use domain `default.service.arpa.` (RFC 6761); registrar MAY rewrite to a broader scope | Network-specific provisioning (e.g., join-time configuration) or fixed IPv6 anycast address `2001:1::3/128`                                      | UDP or TCP; UDP requires retransmission (RFC 1035, RFC 8085) and router-level ingress source-address filtering (BCP 38 / RFC 2827, RFC 7084)                                             |

## 3. SRP Update Structure and Instruction Rules

An SRP Update is a single DNS Update message (RFC 2136) with **one** Zone Section entry, **zero** Update Prerequisites, **one** EDNS(0) Update Lease option (RFC 9664), a SIG(0) signature, and updates composed exclusively of three instruction categories (Section 3.3.1). Deletes MUST precede adds for affected records; otherwise, instruction ordering is unconstrained. Every RR MUST fall within the specified zone.

### 3.1 Service Discovery Instruction (Section 3.3.1.1)

- Contains exactly one `Add To An RRset` or `Delete An RR From An RRset` update for a `PTR` RR whose target is a service instance name present in a Service Description Instruction within the same SRP Update.
- For an `Add`, the matching Service Description Instruction MUST contain a `Delete All RRsets From A Name` followed by `Add` instructions for `SRV` and `TXT` RRs.
- For a `Delete`, the matching Service Description Instruction MUST contain `Delete All RRsets From A Name` with no following `SRV` or `TXT` adds (a `KEY` add is permitted).
- Each service subtype (RFC 6763 Section 7.1) is a separate Service Discovery Instruction. Subtype updates are **atomic** (Section 3.3.4): any previously registered subtype omitted from an update MUST be removed by the registrar.

### 3.2 Service Description Instruction (Section 3.3.1.2)

For a given service instance name:

1. Exactly one `Delete All RRsets From A Name` update (RFC 2136 Section 2.5.3).
2. Zero or one `Add To An RRset` `KEY` RR matching the Host Description `KEY` RR. If omitted for brevity, the registrar MUST behave as if the Host Description `KEY` RR were present (omitted `KEY` RRs are excluded from SIG(0) calculation).
3. Zero or one `Add To An RRset` `SRV` RR.
   - If an `SRV` add is present, there MUST be at least one corresponding `TXT` add, and the `SRV` target MUST equal the hostname in the Host Description Instruction.
   - If no `SRV` add is present, there MUST be no `TXT` adds, and either the name does not exist or its existing `KEY` RR matches the signing key.
4. No other RR types are permitted.
5. **SRV Target Compression (Section 3.2.5.4)**: Unlike RFC 2782 for DNS queries/responses, SRP requesters MAY compress the `SRV` target hostname in an SRP Update, and SRP registrars MUST accept compressed `SRV` targets (while still MUST NOT compress `SRV` targets in authoritative DNS responses).

### 3.3 Host Description Instruction (Section 3.3.1.3)

Every SRP Update MUST contain **exactly one** Host Description Instruction for a single hostname:

1. Exactly one `Delete All RRsets From A Name` RR.
2. Exactly one `Add To An RRset` `KEY` RR containing the public key corresponding to the SIG(0) signing private key, with the `KEY` flags field set to all zeroes by requesters (RFC 4034; registrars MUST store flags as received without checking or modifying them).
3. Either zero `Add` RRs (when removing all services for the host) or one or more `A` and/or `AAAA` RRs. Registrars MAY ignore addresses of insufficient scope (such as link-local RFC 3927 / RFC 4862 addresses).
4. No other RR types are permitted.

## 4. Validation, FCFS Naming, and Response Codes

### 4.1 Validity and Rejection Semantics (Sections 3.3.2, 3.3.3, 3.3.5)

- A DNS Update containing extra non-SRP instructions, any prerequisites, a missing EDNS(0) Update Lease option, or `KEY-LEASE < LEASE` is **not** a valid SRP Update; unless processed as a normal authenticated DNS Update, the registrar MUST reject it with `Refused`.
- **FCFS Conflict Check**: If the hostname or any service instance name already exists in the zone with a different `KEY` RR than the update's `KEY` RR, the registrar MUST reject the update with `YXDomain`. Upon `YXDomain`, the requester MUST choose a new name (e.g., appending sequential or random numbers) or give up.
- **SIG(0) Verification**: After passing conflict checks, the registrar validates the SIG(0) signature against the Host Description `KEY` RR. Invalid signatures MUST be rejected with `Refused`.
- **Mandatory Algorithm (Section 6.6)**: Registrars MUST implement `ECDSAP256SHA256` (DNSSEC algorithm 13) and SHOULD implement algorithms numbered 13 or higher designated `MUST`, `RECOMMENDED`, or `MAY` for validation in RFC 8624 Section 3.1. Requesters MUST NOT assume algorithms numbered below 13 are supported.
- **Successive Updates (Section 3.2.3.3)**: Requesters SHOULD batch changes into one SRP Update within link/message MTU limits (~500 bytes on IEEE 802.15.4) and MUST send sequential updates only after the prior update is acknowledged.
- **Response Codes**: Valid SRP responses return `NoError`, `ServFail`, `Refused`, or `YXDomain`. On non-`NoError` responses, requesters MUST NOT attempt to validate echoed RRs.

### 4.2 TTL Consistency (Section 4)

- Requesters MUST use identical TTLs across all RRs within each RRset in an SRP Update; registrars MUST reject inconsistent RRset TTLs with `Refused` (RFC 2181 Section 5.2).
- Advisory requester TTLs MAY be overridden by the registrar and SHOULD NOT exceed the granted `LEASE` duration. TTLs and lease durations are independent: authoritative responses continue to serve constant RR TTLs even when remaining lease time is shorter.

## 5. Lease Management and Service Removal

- **Dual Leases (Sections 3.2.5.3, 5.1)**: The EDNS(0) Update Lease option carries `LEASE` (typically 2 hours) for service/host RRs (`PTR`, `SRV`, `TXT`, `A`, `AAAA`) and `KEY-LEASE` (typically 14 days, `>= LEASE`) to hold the FCFS name claim while a device is temporarily offline.
- **Response Honor & Clock Skew**: Registrars MUST echo an EDNS(0) Update Lease option in responses; requesters MUST adopt the registrar-granted lease times (whether shorter or longer), compute expiration from initial transmission time (while registrars compute from receipt time), and renew in advance per RFC 9664.
- **Expiration Semantics**: Hostname lease expiry MUST simultaneously remove the hostname, all dependent service instances, and all `PTR` records pointing to them (retaining `KEY` RRs until `KEY-LEASE` expires). Registrars MUST also track per-service-instance leases to purge forgotten services.
- **Explicit Removal (Section 3.2.5.5)**:
  - _All services_: Send Host Description Instruction with `Delete All RRsets From A Name`, no `A`/`AAAA` adds, and `LEASE = 0` (`KEY-LEASE = 0` for permanent release, or nonzero to reserve the name). The registrar MUST delete all dependent service instances and `PTR` records.
  - _Single service_: Send Service Description Instruction with `Delete All RRsets From A Name` and no `SRV`/`TXT` adds (SHOULD also include `PTR` delete; registrar MUST delete pointing `PTR`s regardless). Hostname is preserved and its lease is refreshed.

## 6. Security, Privacy, and Special-Use Domain Rules

- **Key Lifecycle (Section 3.2.5.1)**: Requesters MUST persist a device-unique key pair in stable storage (or read-only storage if non-writable), SHOULD retain it indefinitely, and SHOULD support key erasure/regeneration on factory reset. Keys dedicated to SRP SHOULD NOT be reused for other protocols.
- **Zone Isolation & Filtering (Sections 6.2, 6.3)**: Operators SHOULD isolate SRP in a dedicated subdomain (e.g., `dnssd.example.com.`) rather than an organizational apex, SHOULD prevent non-SRP authenticated updates from overwriting SRP-owned records, and MAY reject prohibited/reserved names (e.g., `www`, `mail`) with `Refused`.
- **Privacy (Section 7)**: Registrars MUST offer DNS-over-TLS (`_dnssd-srp-tls._tcp`); TLS-capable requesters SHOULD NOT fall back to cleartext TCP. To prevent host tracking via public keys, registrars MAY suppress `KEY` records in DNS queries (if the zone is DNSSEC-signed, suppressed `KEY` RRs MUST NOT be stored in the signed zone itself).
- **Special-Use Domain `service.arpa.` (Sections 8, 9)**: Delegated under `arpa.` by IAB/IANA (RFC 3172, RFC 8375). Applications MUST NOT treat `service.arpa.` as trustworthy or expect PKI certificates. Recursive resolvers MUST follow RFC 6303 locally-served zone rules (not forwarding queries for `service.arpa.` or subdomains) EXCEPT forwarding `DS` queries with the `DO` bit set to preserve DNSSEC proof of nonexistence.

## 7. IANA Registrations (Section 10)

| Registry                                                                   | Entry / Value                                | Notes                                                                                                      |
| :------------------------------------------------------------------------- | :------------------------------------------- | :--------------------------------------------------------------------------------------------------------- |
| Special-Use Domain Names & Locally-Served DNS Zones                        | `service.arpa.` (`SERVICE.ARPA.`)            | Delegated; Transport-Independent Locally-Served Zone                                                       |
| `service.arpa.` Subdomain Registry (new, Standards Action / IESG Approval) | `default.service.arpa.`                      | Default domain for SRP Updates                                                                             |
| Service Name and Transport Protocol Port Number Registry                   | `dnssd-srp` (`tcp`), `dnssd-srp-tls` (`tcp`) | Port Number: None; Service Code: None                                                                      |
| IANA IPv6 Special-Purpose Address Registry                                 | `2001:1::3/128`                              | DNS-SD SRP Anycast Address (Source/Dest/Forwardable/Globally Reachable: True; Reserved-by-Protocol: False) |

## 8. Conformance Checklist

- [ ] Requester supports `ECDSAP256SHA256` SIG(0) signing with all-zero `KEY` flags and persistent per-device key storage.
- [ ] Every SRP Update includes exactly one Host Description Instruction, zero prerequisites, consistent per-RRset TTLs, and an EDNS(0) Update Lease option with `LEASE <= KEY-LEASE`.
- [ ] Registrar enforces FCFS `KEY` matching (`YXDomain` on conflict), SIG(0) validation (`Refused` on failure), atomic subtype replacement, and compressed `SRV` target decoding.
- [ ] Registrar supports DNS-over-TLS, honors dual `LEASE`/`KEY-LEASE` expiration, and cascades host/service deletions to dependent `PTR` records.
- [ ] Recursive resolvers treat `service.arpa.` as locally served per RFC 6303 while forwarding `DS` + `DO` queries for DNSSEC validation.
