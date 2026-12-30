# Research Supplement: RFC 9665 -- Service Registration Protocol (SRP) for DNS-Based Service Discovery

- **Batch**: `21513-b474` (`code-producer-seat`, Track E, cells `E628-E630`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: T. Lemon, _Service Registration Protocol for DNS-Based Service Discovery_, RFC 9665, Proposed Standard, June 2025 (`https://www.rfc-editor.org/info/rfc9665/`)
- **Supporting References**: RFC 2136 (DNS Update), RFC 2931 / RFC 3007 (SIG(0) / Secure DNS Dynamic Update), RFC 9664 (DNS Update Lease)

## 1. Purpose and First-Come, First-Served (FCFS) Naming

RFC 9665 defines the **Service Registration Protocol (SRP)** for DNS-Based Service Discovery (DNS-SD), enabling both full-featured hosts and Constrained-Node Network (CNN, RFC 7228) devices to automatically register and maintain service and host records in an authoritative unicast DNS server (an **SRP registrar**) without relying on multicast DNS (mDNS).

SRP builds on standard DNS Update (RFC 2136) with three key extensions:

1. **First-Come, First-Served (FCFS) Naming**: A requester claims an unused hostname and service instance name by signing the update with a public key via **SIG(0)** (RFC 2931). The SRP registrar stores the requester's `KEY` RR and authenticates all subsequent updates against that key, preventing third parties from hijacking registered names.
2. **Two-Tier Leases (RFC 9664)**: Every SRP Update includes an EDNS(0) Update Lease option specifying a **service/record `LEASE`** (default limit: 2 hours) and a longer **`KEY-LEASE`** (default limit: 14 days). Holding the `KEY` RR longer than the service lease protects the name from immediate reclamation while a sleeping or offline device is away.
3. **Domain Policy & Rewriting**: Registrars enforce strict update policy and may rewrite the default registration domain (`default.service.arpa`) into a locally configured zone.

## 2. Message Structure, TTLs, and `KEY` Handling

- **Zone Section**: Every SRP Update MUST contain a single entry in the Zone Section naming the target zone.
- **`KEY` RR Flags**: SRP requesters MUST set the `flags` field of the `KEY` RR to all zeroes; SRP registrars MUST accept and store the `flags` field as received without checking or modifying it.
- **Advisory TTLs**: TTLs supplied by the SRP requester are advisory; the registrar may override them and SHOULD ensure TTLs never exceed the granted lease time.

## 3. Removing Published Services (Section 3.2.5.5)

To take all services on a hostname offline cleanly:

- The requester sends an SRP Update for the hostname with Update Lease `LEASE = 0` and a single Host Description Instruction containing exactly one "Delete All RRsets From A Name" instruction (and no "Add to an RRSet" instructions).
- **Permanent removal vs. name reservation**: Setting `KEY-LEASE = 0` permanently releases the name; keeping `KEY-LEASE` non-zero retains the `KEY` RR so the requester's name stays reserved until it returns.
- **Cascading cleanup**: Upon removing a hostname, the SRP registrar MUST remove all service instances pointing to that hostname and all DNS-SD `PTR` records pointing to those instances (even if not explicitly listed), while preserving `KEY` records if `KEY-LEASE` is non-zero.

## 4. Relevance to DNS-SD and Resolver Testing

For DNS update and service-discovery specs (`developing-today/code`):

- Enforce SIG(0) FCFS ownership checks on both initial registration and subsequent renewals/removals.
- Verify cascading removal of `SRV`/`TXT`/`PTR` records on `LEASE = 0` host deletion while preserving `KEY` RRs when `KEY-LEASE > 0`.
