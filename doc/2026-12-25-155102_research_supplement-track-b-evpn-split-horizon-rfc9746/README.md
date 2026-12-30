# Research Supplement: Track B (B907-B909) -- RFC 9746 BGP EVPN Multihoming Extensions for Split-Horizon Filtering

- Batch: 21513-b685 (`primary-producer-seat`)
- Story / Programme Refs: Refs #21513, Refs #18437, Refs #20785
- Primary Source: [RFC 9746: BGP EVPN Multihoming Extensions for Split-Horizon Filtering](https://www.rfc-editor.org/info/rfc9746/) (J. Rabadan, K. Nagaraj, W. Lin, A. Sajassi, IETF BESS, March 2025; updates RFC 7432 and RFC 8365)
- Scope: Explicit BGP signaling of Split-Horizon Type (SHT) in EVPN Ethernet A-D per-ES routes so operators can select between Local Bias and ESI Label-based split-horizon filtering on dual-capable encapsulations (MPLSoGRE, MPLSoUDP, Geneve, SRv6).

## 1. Split-Horizon Mechanisms and Signaling Rules

EVPN multihoming prevents BUM (Broadcast, Unknown Unicast, Multicast) frames from looping back to a multihomed CE using either **ESI Label-based filtering** (RFC 7432: ingress appends source ESI label / SRv6 Arg.FE2 / Geneve Source-ID TLV; egress drops frames matching local ES) or **Local Bias** (RFC 8365: egress drops frames whose tunnel source IP belongs to a peer NVE sharing the ES; ingress locally replicates to all attached ESs regardless of DF state).

1. **Encapsulation Capability Matrix (Section 1.2, Table 1)**:
   - **Both Local Bias & ESI Label**: MPLSoGRE (default ESI Label), MPLSoUDP (default ESI Label), Geneve (default Local Bias without ESI label, ESI Label if Source-ID TLV present), SRv6 (default ESI Label via Arg.FE2).
   - **ESI Label only**: MPLS and SR-MPLS (no Local Bias).
   - **Local Bias only**: VXLAN, NVGRE, VXLAN-GPE (no ESI Label).
   - Local Bias is valid ONLY for **All-Active** multihoming (incompatible with Single-Active because non-DF ACs are blocked, risking transient loops during DF failover) and requires unchanged next-hop tunnel source IPs between NVEs.
2. **ESI Label Extended Community Flags & IANA Registries (Sections 2.1, 5)**:
   - Establishes the IANA **EVPN ESI Label Extended Community Flags** registry (1-octet Flags field in Type `0x06`, Sub-Type `0x01`):
     - Bits `0-1`: **Multihoming Redundancy Mode** (`00` = All-Active, `01` = Single-Active, `10`/`11` = Unassigned).
     - Bits `2-5`: Unassigned.
     - Bits `6-7`: **Split-Horizon Type (SHT)** (`00` = Default SHT, backwards compatible with RFC 7432/8365; `01` = Local Bias; `10` = ESI Label-based filtering; `11` = Unassigned).
3. **Strict Validation and Treat-As-Withdraw Rules (Section 2.2)**:
   - SHT `01` or `10` MUST NOT be used on single-method encapsulations (VXLAN type 8, NVGRE type 9, MPLS type 10, or missing Tunnel Encapsulation EC) and MUST NOT be set when the Single-Active bit is set; violations MUST trigger **treat-as-withdraw** error handling (RFC 7606).
   - For Geneve (type 19), SHT `10` is valid only if an Ethernet option TLV with a non-zero Source-ID is present.
4. **Administrative vs. Operational SHT & Safe Fallback (Sections 2.3-2.4, 4)**:
   - Every NVE tracks an **administrative SHT** (advertised) and an **operational SHT** (enforced). Operational SHT matches administrative SHT ONLY if all NVEs on the ES advertise the exact same SHT.
   - On any mismatch -- including a legacy RFC 8365 peer advertising SHT `00` -- all upgraded NVEs MUST revert operational SHT to the encapsulation's **Default SHT**.
   - When operational SHT is `01` (Local Bias) or VXLAN/NVGRE, the ESI Label MAY be `0` to conserve label space; if an NVE falls back from `01` to `00` (defaulting to ESI Label on MPLSoUDP/GRE) because a legacy peer joins, it MUST immediately re-advertise a valid non-zero ESI Label.
5. **Multi-Encapsulation Route Grouping (Section 3)**:
   - Encapsulations sharing a single A-D per-ES route must share a compatible split-horizon method; if any encapsulation in the route supports only one method, SHT MUST be `00` (otherwise treat-as-withdraw). If an ES serves EVIs requiring different split-horizon methods, the NVE MUST split Route Targets across distinct A-D per-ES route groups with distinct Route Distinguishers.

## 2. Design Takeaways for developing-today/code

- **Unanimous-Consensus Fallback for Distributed Flags**: RFC 9746's separation of administrative (desired) vs. operational (unanimous) mode -- with automatic deterministic fallback to a safe legacy default on any peer mismatch -- is an ideal pattern for rolling out wire-protocol capability flags in multi-node `id-sync` meshes without split-brain loops.
- **Fail-Closed Validation on Incompatible Flags**: Enforce treat-as-withdraw / reject semantics when mutually exclusive redundancy and filtering flags are combined (e.g., Single-Active + non-zero SHT).
