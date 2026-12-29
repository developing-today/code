# RFC 9541: I-SID-Based Customer MAC Flush in PBB-EVPN

- **Status:** Proposed Standard (March 2024)
- **Working Group / Area:** BESS / Routing Area (RTG)
- **Authors:** J. Rabadan (Ed.), S. Sathappan, K. Nagaraj, M. Miyake, T. Matsuda
- **DOI:** `10.17487/RFC9541`
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9541/
- **Extends:** RFC 7623 (PBB-EVPN), RFC 7432 (BGP MPLS-Based EVPN)
- **Related Standards:** ITU-T G.8032 (Ethernet Ring Protection Switching), RFC 4762 (VPLS LDP)

## 1. Overview & Motivation

In Provider Backbone Bridging EVPN (PBB-EVPN, RFC 7623), existing Customer MAC (C-MAC) flush procedures rely on multihomed Ethernet Segments (non-null ESIs) and shared Backbone MAC (`B-MAC/0`) route updates. When access networks manage their own redundancy (e.g., ITU-T G.8032 rings or active/standby VPLS pseudowires) over single-homed Attachment Circuits with **null ESIs (`ESI = 0`)**, AC failures or manual switchovers do not trigger RFC 7623 C-MAC flush, causing blackholing until C-MAC aging expires. Moreover, reusing `B-MAC/0` flush flushes all I-SIDs behind a PE rather than only the affected service instance.

RFC 9541 defines **PBB-EVPN I-SID-based C-MAC flush**, encoding the specific `I-SID` in the Ethernet Tag ID of an EVPN MAC/IP Advertisement route (`B-MAC/I-SID` route) to flush only C-MACs associated with that `(B-MAC, I-SID)` pair. It works for both null ESs and Single-Active non-null / virtual ESs, coexists with RFC 7623 PEs, and survives BGP Route Reflector aggregation.

## 2. EVPN BGP Encoding (`B-MAC/I-SID` Route, Section 3)

No new BGP attributes or extended communities are introduced. RFC 9541 reuses the EVPN MAC/IP Advertisement route (RFC 7432) and the MAC Mobility extended community (`Type = 0x06`, `Sub-Type = 0x03`):

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|   Type=0x06   | Sub-Type=0x03 |     Flags     |  Reserved=0   |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                        Sequence Number                        |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
+---------------------------------------+
|          Route Distinguisher          |
+---------------------------------------+
|                ESI = 0                |
+---------------------------------------+
|        Ethernet Tag ID = I-SID        |
+---------------------------------------+
|         MAC Address Length = 48       |
+---------------------------------------+
|             B-MAC Address             |
+---------------------------------------+
|          IP Address Length = 0        |
+---------------------------------------+
|              MPLS Label1              |
+---------------------------------------+
```

- **RD & RT:** Uses the EVI's RD and RT (or an RT auto-derived from the I-SID per RFC 7623).
- **Ethernet Tag ID:** Encodes the non-zero `I-SID` whose C-MACs must be flushed (contrasting with `B-MAC/0` routes where Ethernet Tag ID is `0`).
- **MAC Address:** Encodes the source `B-MAC` address (shared or dedicated per-ES).
- **MAC Mobility Sequence Number:** Incrementing the Sequence Number between updates for the same `B-MAC/I-SID` signals a C-MAC flush notification for that `(B-MAC, I-SID)`.

## 3. Operational Procedures (Section 4)

Enabling or disabling I-SID-based C-MAC flush SHOULD be an administrative option configurable per PE and per I-SID (I-Component).

### 3.1 Activation (Section 4.1)

1. Each PE continues to advertise its `B-MAC/0` route as in RFC 7623; **only `B-MAC/0` routes** add or withdraw B-MAC entries in the B-component MAC-VRF.
2. When I-SID-based C-MAC flush is activated for `I-SID1`, the PE also advertises `B-MAC/I-SID1` (usable for both shared and dedicated per-ES B-MACs).
3. Receiving PEs MUST use `B-MAC/I-SID` routes strictly for C-MAC flush and MUST NOT install or withdraw B-MAC entries in MAC-VRFs from them.

### 3.2 Flush Generation (Section 4.2)

- **AC Down (I-SID still active locally):** MUST advertise `B-MAC/I-SID` with an incremented MAC Mobility Sequence Number.
- **AC Down (entire local I-SID goes operationally down):** Withdraw the `B-MAC/I-SID` route for that I-SID.
- **AC Up:** SHOULD NOT generate a `B-MAC/I-SID` update unless it brings the local I-SID operationally up (in which case advertise `B-MAC/I-SID`).
- **Access Flush Propagation:** An AC receiving a G.8032 or other access-protocol flush MAY propagate it by advertising `B-MAC/I-SID` with an incremented Sequence Number.

### 3.3 Flush Processing on Reception (Section 4.3)

- A received `B-MAC/I-SID` route (non-zero I-SID) MUST NOT add or remove any B-MAC from the MAC-VRF.
- An update for a previously received `B-MAC/I-SID` with an incremented Sequence Number MUST flush all C-MACs bound to that `(B-MAC, I-SID)` pair and MUST NOT flush C-MACs for the same I-SID bound to other B-MACs.
- A received `B-MAC/I-SID` withdraw (non-zero I-SID) MUST flush all C-MACs bound to that `(B-MAC, I-SID)`.
- Standard RFC 7623 `B-MAC/0` flush rules remain active and MUST still be observed.

## 4. Security & IANA Considerations

- **Security (Section 6):** Inherits RFC 7623 security considerations. Because per-I-SID `B-MAC/I-SID` routes add control-plane memory and CPU overhead, it is **RECOMMENDED** to enable this feature only where needed (not by default on all PEs/I-SIDs).
- **IANA (Section 7):** No IANA actions.
