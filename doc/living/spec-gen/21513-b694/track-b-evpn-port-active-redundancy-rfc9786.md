# RFC 9786: EVPN Port-Active Redundancy Mode

- **Batch / Track**: `21513-b694` / Track B (`B919-B921`)
- **Primary Source**: RFC 9786 -- _EVPN Port-Active Redundancy Mode_ (P. Brissette, LA. Burdet, Ed., B. Wen, E. Leyton, J. Rabadan; IETF BESS WG; June 2025; Proposed Standard)
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9786/
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Architectural Properties

RFC 9786 defines an open-standards active/standby Multi-Chassis Link Aggregation (MC-LAG) redundancy mode in EVPN operating at **interface (`<ES>`) granularity** rather than per-VLAN granularity:

- Eliminates proprietary or ICCP/LDP (RFC 7275 / RFC 5036) inter-chassis control planes.
- Supports `1+N` multi-homing redundancy mediated through standard BGP Route Reflectors.
- Provides deterministic QoS and fate sharing across all VLANs on an access interface.
- Underlay-independent across MPLS, VXLAN, and SRv6, and supports both L2 services and L3 / Integrated Routing and Bridging (IRB) deployments.

## 2. Access-Side LAG, ESI Signaling, and Standby Blocking

1. **CE LAG Configuration**: The CE connects to peering PEs using a single LAG. Peering PEs MUST present identical LACP parameters (system ID, port priority, and port key) toward the CE.
2. **ESI Assignment & Route Signaling**: An ESI is assigned per access interface. Peering PEs signal **Single-Active** redundancy mode in the ESI Label Extended Community of the Ethernet A-D per ES route; split-horizon filtering SHOULD be enabled for L2 services.
3. **Non-DF Standby Behavior**: Non-DF PEs SHOULD bidirectionally block both ingress and egress traffic across all VLANs on the standby interface. A non-DF PE MAY place the access interface operationally down or signal **LACP Out of Sync** (warm-standby) for faster failover convergence.

## 3. Port-Mode DF Election Capability (`P` Bit) and Algorithms

RFC 9786 allocates **Bit `5` (`P` = Port Mode Designated Forwarder Election)** in the IANA _DF Election Capabilities_ bitmap (alongside Bit `0` `D` Don't Preempt from RFC 9785, Bit `1` `A` AC-DF from RFC 8584, and Bit `3` `T` Time Synchronization from RFC 9722):

- **Unanimity Requirement**: All PEs attached to the ES MUST advertise `P = 1`. If any PE does not advertise `P = 1`, PEs MUST fall back to standard per-VLAN DF election (RFC 7432 / RFC 8584).
- **AC-DF (`A` Bit) Mutual Exclusion**: When `P = 1`, the sender MUST set `A = 0` (AC-DF disabled). If a PE receives a route with both `P = 1` and `A = 1`, it MUST ignore the `A` bit.
- **Per-ES DF Algorithms** (removing Ethernet Tag from the election input):
  1. **Modulo**: `(Es mod N) = i`, where `Es` is derived from **ESI bytes 3 through 6** (0-indexed octets 3..6) and `N` is the number of candidate PEs.
  2. **Highest Random Weight (HRW)**: Computes CRC-32 over `(Es)` omitting the Ethernet Tag; ties break by numerically lowest PE IP address.
  3. **Preference-Based (RFC 9785)**: Operates directly at port level and is fully compatible with Bit `0` (`D` Don't Preempt) for non-revertive active/standby failover.

## 4. Fast Convergence with EVPN L2-Attr Extended Community

To accelerate remote PE convergence on port failover without waiting for per-EVI route churn:

- PEs SHOULD include the **EVPN L2-Attr Extended Community** (RFC 8214) in the **Ethernet A-D per ES route**.
- Only the `P` (Primary) or `B` (Backup) bits in the Control Flags field may be set; **all other Control Flag bits and fields (such as L2 MTU) MUST be set to `0`**.
- On receiving PEs supporting RFC 9786, the per-ES `P`/`B` flags override per-EVI `P`/`B` flags for all EVIs bound to that ES.
- **Backward Compatibility**: Remote PEs implementing only RFC 7432 / RFC 8214 ignore the L2-Attr community on Ethernet A-D per ES routes and continue using standard per-EVI procedures.

## 5. IANA Allocations and Conformance Checks

- **IANA Allocation**: _DF Election Capabilities_ bitmap Bit `5` = `P` (Port Mode Designated Forwarder Election).
- **Conformance Checks**:
  1. Confirm `P = 1` requires unanimity across all ES peers and falls back to RFC 7432 / RFC 8584 when any peer omits `P = 1`.
  2. Confirm `A` (AC-DF) is always transmitted as `0` when `P = 1` and ignored if received set.
  3. Confirm Modulo uses ESI bytes 3-6 and HRW omits Ethernet Tag from CRC-32 calculation.
  4. Confirm Ethernet A-D per ES L2-Attr sets only `P` or `B` and zeros all other bits and fields.
