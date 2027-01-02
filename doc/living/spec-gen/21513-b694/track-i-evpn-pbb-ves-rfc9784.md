# RFC 9784: Virtual Ethernet Segments for EVPN and Provider Backbone Bridge EVPN

- **Batch / Track**: `21513-b694` / Track I (`I916-I918`)
- **Primary Source**: RFC 9784 -- _Virtual Ethernet Segments for EVPN and Provider Backbone Bridge EVPN_ (A. Sajassi, P. Brissette, R. Schell, J. Drake, J. Rabadan; IETF BESS WG; June 2025; Proposed Standard)
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9784/
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Applicability

RFC 9784 extends EVPN (RFC 7432), PBB-EVPN (RFC 7623), and EVPN over IP (RFC 8365) so that an Ethernet Segment can be associated with a set of Ethernet Virtual Circuits (EVCs / VLANs) on an External Network-to-Network Interface (ENNI) or with a set of MPLS LSP pairs / Pseudowires (PWs) rather than an entire physical port. Such a logical segment is termed a **Virtual Ethernet Segment (vES)** and is identified by a **Virtual Ethernet Segment Identifier (vESI)**.

- **In Scope**:
  - Ethernet access networks (ENNIs carrying multiple EVCs) in both Single-Active (SA) and All-Active (AA) multi-homing modes (with SA mandatory and AA optional per R1a).
  - MPLS/IP access networks (LSP pairs / PWs) in **Single-Active** redundancy mode only.
- **Out of Scope**:
  - EVPN over SRv6 (RFC 9252).
  - All-Active multi-homing over MPLS/IP access networks.

## 2. Core Functional Requirements (R1a-R7a)

| Req ID  | Area                          | Normative Requirement                                                                                                                                                                                                                             |
| ------- | ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| R1a     | Mixed redundancy on ENNI      | A PE MUST support single-homed and Single-Active multi-homed vESes concurrently on the same physical ENNI; it MAY also support All-Active vESes on that ENNI.                                                                                     |
| R2a     | Local switching               | A PE MUST support local switching among vESes belonging to the same EVI on the same physical ENNI.                                                                                                                                                |
| R3a-R3d | Service interface mapping     | Each EVC or PW mapped to a vES MUST support either a single Broadcast Domain (BD) or a VLAN-aware bundle service interface, preserving distinct per-EVC/per-PW tag boundaries.                                                                    |
| R4a-R4b | DF election                   | Designated Forwarder (DF) election MUST run per `(vESI, Ethernet Tag)` across `m` EVCs spanning `n` ENNIs on `p` PEs (`n >= p >= m >= 2`). The default DF election wait timer is 3 seconds, and the baseline modulo algorithm is `(V mod N) = i`. |
| R5a-R5b | Independent OAM               | EVC health MUST be monitored independently via Ethernet OAM (RFC 7023); MPLS LSP / PW access links MUST be monitored via RFC 4377 / RFC 6310 mechanisms so individual vES failures are detected without tearing down the parent ENNI.             |
| R6a-R6d | Failure isolation & MAC flush | Failure of a single-homed or All-Active vES MUST NOT trigger MAC flush for unaffected segments; failure of a Single-Active vES flushes only the impacted I-SID / C-MAC entries.                                                                   |
| R7a     | Fast convergence              | Physical ENNI / port failures affecting large numbers of vESes MUST support mass-withdraw fast convergence without flooding BGP with individual per-vES withdrawals.                                                                              |

## 3. PBB-EVPN B-MAC Assignment and C-MAC Flush

For PBB-EVPN deployments (RFC 7623):

1. **Single-homed vESes**: A PE allocates one shared Backbone MAC (B-MAC) per PE covering its single-homed vESes.
2. **Single-Active vESes**: A PE allocates one shared B-MAC per `(PE, ENNI)` pair (or per physical port grouping).
3. **All-Active vESes**: A PE allocates one dedicated B-MAC per All-Active vES (shared across the multi-homing PEs for that vES).
4. **Per-I-SID C-MAC Flush**: When an individual Single-Active vES fails on a healthy ENNI, the PE triggers granular C-MAC flush scoped to the affected I-SID using the B-MAC/I-SID route procedure defined in RFC 9541, avoiding unnecessary flooding across unrelated I-SIDs sharing the same ENNI B-MAC.

## 4. Physical Port Failure Grouping and Coloring

When an entire physical ENNI fails, withdrawing thousands of individual Ethernet A-D per ES or ES routes can delay convergence. RFC 9784 defines a coloring and grouping mechanism:

- **Port Coloring**: Each vES hosted on a physical ENNI is associated with that port's color, encoded as the port MAC address inside the **EVPN Router's MAC Extended Community** (RFC 9135) attached to the per-vES routes.
- **EVPN Grouping Ethernet A-D per ES Route**:
  - Advertised per physical port using a **Type 3 ESI** where the 6-octet System MAC Address holds the port color MAC and the 3-octet Local Discriminator is set to `0xFFFFFF`.
  - **MUST NOT** include the ESI Label Extended Community; if a receiving PE sees an ESI Label Extended Community on a Grouping Ethernet A-D per ES route, it MUST ignore that community.
- **PBB-EVPN Grouping B-MAC Route**: Optionally advertised for the physical port color in PBB-EVPN to achieve equivalent single-message mass-withdraw.
- **Mass-Withdraw Trigger**: Upon physical ENNI failure, the PE withdraws the single Grouping route first (prioritized ahead of individual vES withdrawals). Remote PEs receiving the Grouping withdrawal immediately invalidate all vESes carrying the matching port color and recompute DF election across those vESes in a single BGP update cycle.

## 5. Verification Checklist and IANA Notes

- **IANA Considerations**: RFC 9784 introduces no new IANA registries or allocations; it reuses existing EVPN route types, Type 3 ESI encoding (`0xFFFFFF` discriminator), and the EVPN Router's MAC Extended Community (RFC 9135).
- **Conformance Checks**:
  1. Confirm per-`(vESI, Ethernet Tag)` DF election isolates EVC failures on a shared ENNI without triggering unrelated MAC flushes.
  2. Confirm Grouping Ethernet A-D per ES route omits the ESI Label Extended Community and sets Type 3 ESI local discriminator to `0xFFFFFF`.
  3. Confirm Grouping route withdrawal is prioritized over per-vES withdrawals during physical ENNI down events.
  4. Confirm MPLS/PW access deployments restrict vES redundancy to Single-Active mode.

## Fleet Schedule Registry & CI Cross-Reference

Recurring documentation, drift, and verification cadences governing this repository are tracked in [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (verified at `e5eca3d741a9`: `Verification` L66–L297 5/5 cited in-repo paths present and `Surface 4` GitHub Actions schedules `L732–L843` 98/98 active cron workflows matched across 193 `.github/workflows/*.yml` files; `.github/workflows/id-mark-assets.yml` registered at `L843`).

Relevant scheduled workflows:

- [`drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`)
- [`code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, cron `17 7 * * *`, `workflow_dispatch`)
- [`fleet-docs.yml`](../../../../.github/workflows/fleet-docs.yml) (`name: fleet docs`, cron `17 7 * * *`, `workflow_dispatch`)
- [`id-docs.yml`](../../../../.github/workflows/id-docs.yml) (`name: id docs`, `pull_request`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`)
