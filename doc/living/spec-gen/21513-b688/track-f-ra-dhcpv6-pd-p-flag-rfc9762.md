# RFC 9762: Using Router Advertisements to Signal the Availability of DHCPv6 Prefix Delegation to Clients (Track F, F910-F912)

- **Batch:** `21513-b688` (Track F: `F910`, `F911`, `F912`)
- **Primary Source:** RFC 9762, _Using Router Advertisements to Signal the Availability of DHCPv6 Prefix Delegation to Clients_ (L. Colitti, J. Linkova, X. Ma, Ed., D. Lamparter, IETF 6MAN WG, June 2025, Proposed Standard; updates RFC 4861, RFC 4862) - https://www.rfc-editor.org/info/rfc9762/
- **Issue References:** Refs #21513, Refs #18437, Refs #20785

## 1. Wire Format, IANA Allocation, and RFC Updates (F910)

RFC 9762 defines the 1-bit **P flag (DHCPv6-PD Preferred Flag)** in the IPv6 Neighbor Discovery Prefix Information Option (PIO) to signal that the network prefers the RFC 9663 per-client DHCPv6 Prefix Delegation (DHCPv6-PD) model over individual on-link SLAAC or DHCPv6 `IA_NA` address assignment.

### 1.1 PIO Flag Allocation (Sections 5 & 12)

- **Registry:** IPv6 Neighbor Discovery Prefix Information Option Flags (RFC 8425).
- **Bit Position:** Bit `3` (immediately following `L` = bit 0, `A` = bit 1, `R` = bit 2 per RFC 6275; followed by 4-bit `Rsvd1`).
- **Independence from RA M/O Flags:** The P flag is independent of the RA `M` and `O` bits. Networks wishing to serve legacy DHCPv6-PD clients (such as RFC 7084 CE routers) that do not support the P flag SHOULD also set `M` or `O` to `1`.

### 1.2 Normative Updates to RFC 4861 and RFC 4862 (Section 9)

1. **RFC 4861 Section 4.2:** Updates the RA flag note to: _"If the M, O, or P (RFC 9762) flags are not set, this indicates that no information is available via DHCPv6."_
2. **RFC 4862 Section 5.5.3 (PIO Processing Order):**
   - Step (a): If the prefix is link-local, silently ignore the PIO.
   - Step (b): If the P flag is set and the node implements RFC 9762, it SHOULD treat the Autonomous (`A`) flag as unset and use prefix delegation per RFC 9762.
   - Step (c): If the `A` flag is not set, silently ignore the PIO.
   - Step (d): If `preferred lifetime > valid lifetime`, silently ignore the PIO.
   - Step (e): Otherwise proceed with SLAAC address formation if `Valid Lifetime != 0`.

## 2. Router and Client State Machines (F911)

### 2.1 Router Behavior (Section 6)

- Routers SHOULD default `P = 0` unless explicitly configured by an operator.
- Routers SHOULD allow per-prefix configuration of the P flag (e.g., `P = 1` on a global prefix while `P = 0` on a ULA RFC 4193 prefix).
- Routers MUST allow `P` and `A` to be configured independently; toggling `P` MUST NOT automatically modify `A`.

### 2.2 Client P-Flag Tracking and DHCPv6-PD Lifecycle (Section 7.1)

Applies only to clients supporting DHCPv6-PD; non-PD clients MUST ignore `P`. Link-local PIOs MUST be ignored.

Per interface, the client MUST maintain a **P-flag prefix list** of all non-link-local prefixes received in PIOs with `P = 1` and `preferred lifetime > 0`:

| State Transition                                                                                          | Required Client Action                                                                                                                                                                 |
| :-------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Prefix preferred lifetime reaches `0` (expiry or PIO with `preferred lifetime == 0`)                      | MUST remove prefix from the list.                                                                                                                                                      |
| List length transitions `0 -> 1`                                                                          | SHOULD start DHCPv6-PD (`IA_PD`) using a prefix-length hint (RFC 8415 Sec. 18.2.4) short enough for SLAAC, unless already running PD.                                                  |
| List length transitions `1 -> 0`                                                                          | SHOULD stop requesting/renewing via DHCPv6-PD if no other reason exists; existing delegated prefix lifetimes remain unaffected.                                                        |
| Prefix added to or removed from list while delegated prefix(es) already held (and list remains non-empty) | MUST treat as configuration change (RFC 8415 Sec. 18.2.12) and MUST issue DHCPv6 `REBIND`.                                                                                             |
| Client requests DHCPv6-PD for P-flagged PIOs                                                              | SHOULD NOT form SLAAC addresses from PIOs with both `P=1` and `A=1`; if all processed PIOs have `P=1`, SHOULD NOT include `IA_NA` in `Solicit`. MAY keep already-configured addresses. |
| No SLAAC-suitable prefix obtained via DHCPv6-PD                                                           | MAY disable further P-flag processing on that interface to fall back to SLAAC (`A=1`) and/or `IA_NA`.                                                                                  |
| Absence of any PIO with `P=1` (Section 7.3)                                                               | Purely a positive signal; absence MUST NOT disable explicitly configured or default DHCPv6-PD (e.g., CE routers).                                                                      |

### 2.3 Delegated Prefix Usage and Loop Prevention (Section 7.2)

- If a delegated prefix is too long for SLAAC, the client MUST ignore it (RFC 9663 Section 7).
- If shorter than required for SLAAC, the client SHOULD accept it and sub-allocate SLAAC-suitable prefixes for host addresses, VMs/containers, or downstream interfaces.
- Downstream RA advertisement MUST NOT occur on the upstream interface where the prefix was obtained.
- **Routing-loop prevention:** The client MUST NOT send or forward packets destined to a delegated prefix back out the interface on which that prefix was received (prevent via downstream interface assignment or a high-metric discard route).

## 3. On-Link Redirects, Source Selection, Multihoming, and Security (F912)

### 3.1 Forwarding, Source Address Selection, and Multihoming (Sections 7.4, 7.5, 8)

- **On-link communication (Section 7.4):** Because peer clients hold distinct delegated prefixes (perceived as off-link), hosts supporting the P flag SHOULD process ICMPv6 Redirects (RFC 4861 Section 4.5) to enable direct peer-to-peer forwarding.
- **Source address selection (Section 7.5):** Addresses formed from a delegated prefix SHOULD be treated as assigned to the interface on which the prefix was received for RFC 6724 Rule 5 candidate selection.
- **Multihoming (Section 8):** Hosts implementing RFC 6724 Rule 5.5 SHOULD associate each delegated prefix with the link-local address(es) of all DHCPv6 server(s) or relay(s) that sent `REPLY` packets carrying that prefix.

### 3.2 Security and Privacy Considerations (Sections 10 & 11)

- **Rogue RAs / RA-Guard (RFC 6105):** Without RA-Guard, an attacker setting `P = 1` on links lacking DHCPv6-PD can suppress SLAAC and delay connectivity, or toggle `P` to induce `REBIND` storms (mitigated by RFC 8415 Section 14.1 client rate-limiting).
- **Rogue DHCPv6 / DHCPv6-Shield (RFC 7610):** Required to prevent rogue DHCPv6 servers from delegating invalid prefixes.
- **Privacy (Section 11):** Persistent per-client prefix assignment enables tracking via the upper 64 bits (see RFC 9663 Section 13); initiating DHCPv6 may expose client metadata such as hostname.

### 3.3 Verification Assertions

- PIO bit 3 parser/serializer keeps `P` independent of `A`, `L`, `R`, and RA `M`/`O`.
- State machine triggers `REBIND` on any non-empty P-list membership change, ignores link-local PIOs, rejects overly long delegated prefixes, and installs a loop-prevention discard route when the prefix is not assigned to another interface.
- Absence of `P = 1` never tears down explicitly configured DHCPv6-PD.

## 4. Schedule Registry Cross-Reference

Recurring schedule ownership and drift governance are tracked in [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (verified at `0da9bae627c5`; Surface 4 currently lists 95 of 96 scheduled workflows in `.github/workflows/`):

- [`drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`): scheduled at `17 8 * * *` (UTC) with `workflow_dispatch`.
- [`code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`): scheduled at `17 7 * * *` (UTC) with `workflow_dispatch`.
- [`fleet-docs.yml`](../../../../.github/workflows/fleet-docs.yml) (`name: fleet docs`): scheduled at `17 7 * * *` (UTC) with `workflow_dispatch`.
