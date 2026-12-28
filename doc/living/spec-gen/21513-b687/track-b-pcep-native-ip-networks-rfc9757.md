# Track B (B910-B912): PCEP Extensions for Native IP Networks (RFC 9757)

- Batch: `21513-b687` (`offset-producer-seat`)
- Continuation Target: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- Primary Source: [RFC 9757: Path Computation Element Communication Protocol (PCEP) Extensions for Native IP Networks](https://www.rfc-editor.org/info/rfc9757/) (A. Wang, B. Khasanov, S. Fang, C. Zhu, IETF PCE WG, March 2025, Experimental)

## 1. B910: Capability Negotiation and Native IP CCI Framing

RFC 9757 specifies Experimental PCE-as-a-Central-Controller (PCECC, RFC 9050) extensions for Centralized Control Dynamic Routing (CCDR, RFC 8821) in Native IP networks (no RSVP/LDP/MPLS):

- **OPEN Advertisement (Section 4.1)**:
  - New Path Setup Type (`PST = 4`, `Native IP TE Path`) in `PATH-SETUP-TYPE-CAPABILITY TLV`.
  - New `N` flag (`NATIVE-IP-TE-CAPABILITY`, bit `30`) in `PCECC-CAPABILITY` sub-TLV; both PCC and PCE MUST set `N=1`.
  - Validation errors (each MUST terminate the PCEP session): `PST=4` without `PCECC-CAPABILITY` sub-TLV -> `PCErr (10, 33)`; `PST=4` without `N=1` -> `PCErr (10, 39)`; Native IP operation without mutual capability -> `PCErr (19, 29)`.
- **Central Control Message Framing (`PCInitiate` / `PCRpt`, Sections 5.1-5.2)**:
  - Uses `CCI` Object-Class `44`, `Object-Type = 2` (`Native IP`), which MUST carry the `Symbolic Path Name TLV` (RFC 8231) to bind `BPI`, `EPR`, and `PPA` instructions to the same E2E TE path.
  - Exactly ONE of `BPI`, `EPR`, or `PPA` MUST accompany a `CCI (Object-Type=2)`: missing -> `PCErr (6, 19)`; more than one -> `PCErr (19, 22)`. When `CCI Object-Type != 2`, `BPI`/`EPR`/`PPA` SHOULD NOT appear and MUST be ignored if present.

## 2. B911: New Objects (BPI, EPR, PPA) and Loop-Free Procedures

- **BGP Peer Info (`BPI`, Object-Class `46`, Types `1`=IPv4 / `2`=IPv6, Sections 6.1, 7.2)**:
  - Carries 4-byte `Peer AS Number`, 1-byte `ETTL`, `Status` (`1`=Established, `2`=In Progress, `3`=Down), `Error Code` (`1`=AS mismatch, `2`=Peer IP unreachable), `Flag` bit `7` (`T` bit: `0`=Raw destination forwarding, `1`=IP-in-IP Tunnel mode per RFC 2003), and dedicated unicast `Local`/`Peer IP Address`.
  - Local/Peer IPs MUST NOT overlap existing BGP sessions (`PCErr (33, 1)` Local IP in use; `PCErr (33, 2)` Remote IP in use).
- **Explicit Peer Route (`EPR`, Object-Class `47`, Types `1`=IPv4 / `2`=IPv6, Sections 6.2, 7.3)**:
  - Installs host routes (`Route Priority`, `Peer Address`, `Next Hop`) with higher priority than dynamic IGP but lower priority than manual/NETCONF static routes.
  - **Loop-Free Ordering**: MUST deploy `EPR` to on-path PCCs in **reverse E2E path order** and remove in **forward E2E path order**; path updates MUST install new CCI/EPR before removing old CCI/EPR.
  - Unreachable next-hop -> `PCErr (33, 3)`; Peer mismatch vs. `BPI` (or missing `BPI`) -> `PCErr (33, 4)`.
- **Peer Prefix Advertisement (`PPA`, Object-Class `48`, Types `1`=IPv4 / `2`=IPv6, Sections 6.3, 7.4)**:
  - Sent only to edge BGP routers; advertised prefixes MUST go solely to the indicated peer. Address-family mismatch (`1/1` IPv4 vs. `2/1` IPv6) -> `PCErr (33, 5)`; Peer mismatch vs. `BPI` -> `PCErr (33, 6)`.

## 3. B912: Cleanup, Resilience, and Security Considerations

- **Explicit Cleanup & State Timeout (Sections 6.5, 10)**: Removing Native IP state requires explicit `PCInitiate` cleanup with `SRP` `R=1` for `PPA`, `EPR`, and `BPI`; unknown Native IP info on cleanup triggers `PCErr (19, 30)` carrying the `SRP` object. On PCE failure, PCCs retain CCIs across the State Timeout Interval (RFC 8281 / RFC 9050) for redelegation before cleanup.
- **Security (Section 12)**: Because the PCE controls BGP sessions, host routes, and prefix advertisements, PCEP sessions SHOULD authenticate the PCE and run over PCEPS TLS (RFC 8253) with RFC 9050 protections; optional `BPI` TLVs may carry BGP transport security parameters (e.g., TCP-AO RFC 5925 / key chain RFC 8177).

## 4. Conformance Checklist

1. Enforce mutual `PST=4` + `PCECC-CAPABILITY` bit 30 (`N`) negotiation and terminate sessions on `PCErr (10, 33)`, `(10, 39)`, or `(19, 29)`.
2. Validate exactly one of `BPI` (46), `EPR` (47), or `PPA` (48) per `CCI Object-Type=2` message carrying `Symbolic Path Name TLV`.
3. Sequence `EPR` installations in reverse E2E hop order and removals in forward E2E hop order to prevent transient forwarding loops.
4. Enforce dedicated Native IP BGP peer addresses and emit `Error-Type=33` (`Error-value 1-6`) on IP overlap, unreachable next-hop, or `BPI`/`EPR`/`PPA` mismatches.
