# RFC 10101 -- Virtual Private Network (VPN) Prefix Outbound Route Filter (ORF) for BGP-4

- Source: [RFC 10101](https://www.rfc-editor.org/info/rfc10101/) (Experimental, December 2026)
- Authors: W. Wang, A. Wang, H. Wang, G. Mishra, J. Dong (IETF IDR)
- Tracking: Refs #21513, Refs #18437, Refs #20785

## 1. Problem Statement and Experimental Scope

When multiple VPN Routing and Forwarding (VRF) instances exchange VPN routes over a single shared intra-domain iBGP session (typically with a Route Reflector), excessive VPN route announcements in one VRF can exhaust CPU and memory on a Provider Edge (PE) router and degrade other VRFs. Existing tools (RTC RFC 4684, Address Prefix ORF RFC 5292, CP-ORF RFC 7543, PE-CE Max Prefix, and local per-VRF limits) cannot dynamically suppress overload routes from an interested VRF at the upstream sender.

RFC 10101 defines an experimental BGP Outbound Route Filter (ORF Type 66, carried in BGP ROUTE-REFRESH per RFC 5291) that lets an overloaded receiver signal overload criteria -- Route Distinguisher (RD), Route Target (RT), Source PE, and optional Route Type -- upstream so the sender suppresses matching VPN routes.

Supported AFI/SAFI combinations:

- IPv4 (1) / IPv6 (2) with MCAST-VPN (5) or MPLS-labeled VPN address (128).
- L2VPN (25) with BGP EVPN (70), VPLS (65), or MCAST-VPLS (8).

## 2. Wire Encoding and Optional TLVs

ROUTE-REFRESH ORF header fields:

- `When-to-refresh`: `IMMEDIATE` or `DEFER`.
- `ORF Type`: `66` (VPN Prefix ORF).

Common part (1 octet, registered in IANA "ORF Entry Bits"):

- Bits `0-1` (`Action`): `0` = `ADD`, `1` = `REMOVE`, `2` = `REMOVE-ALL`; value `3` is unrecognized and MUST cause removal.
- Bit `2` (`Match`): MUST be `1` (`DENY`). If `0` (`PERMIT`), the receiver MUST discard the entry and warn the operator. Non-matching routes are implicitly permitted.
- Bit `3` (`O-bit`, Overload VPN routes process method): `0` (default) means withdraw all previously advertised matching routes and stop sending them; `1` means keep previously sent matched routes advertised (including across subsequent route-refresh/updates) while suppressing newly learned matched routes.
- Bits `4-7`: Reserved (set to zero, ignored on receipt).

Type-specific part (omitted for `REMOVE-ALL`):

- `Sequence` (4 octets): evaluation order; non-contiguous values SHOULD be used for future rule insertion.
- `Length` (2 octets): length of the ORF entry.
- `Route Distinguisher` (8 octets): target RD (`0` matches all VPN prefixes).
- `Optional TLVs`: unrecognized TLV MUST cause the entire ORF entry to be discarded.

Defined VPN Prefix ORF TLV Types (IANA "VPN Prefix ORF TLV Type": 0-127 IETF Review, 128-255 FCFS):

- `0`: Reserved.
- `1`: IPv4 Source PE TLV (Length `4`, IPv4 Next Hop).
- `2`: IPv6 Source PE TLV (Length `16`, global IPv6 Next Hop).
- `3`: Source PE Identifier TLV (Length `4`, `ORIGINATOR_ID` from SPE EC). At most one Source PE TLV MAY appear per ORF entry; multiple Source PE TLVs MUST cause the entire entry to be ignored.
- `4`: Route Target TLV (Length `8*n`, mandatory in VPN Prefix ORF entries; single RT matches if present in a route's RT set, multiple RTs require an exact match).
- `5`: Route Type TLV (Length `1`, matches VPN route's Route Type field).

## 3. Source PE Extended Community (SPE EC)

To preserve source PE identity across multi-address PEs and Option B ASBR next-hop rewrites where non-transitive `ORIGINATOR_ID` is lost, Section 6 defines the Source PE Extended Community:

- Type: `0x03` (Transitive Opaque Extended Community).
- Sub-Type: `0x0a` (IANA assigned).
- `ORIGINATOR_ID` (32 bits): source PE identifier; MUST NOT be altered along the advertisement path once attached.
- `Reserved` (16 bits): set to `0` by sender, ignored by receiver.
- An RR/ASBR preserves any existing SPE EC, otherwise copies `ORIGINATOR_ID` if present, otherwise inserts the source PE's `router-id`.

## 4. Sender/Receiver Procedures, Quotas, and Operational Safety

Sender conflict guard (Section 5.1):

- Before originating an ORF entry, the PE MUST check whether any RT of the overloaded routes is also imported by another non-overloaded VRF on the same device. If a conflict exists (or only a subset of VRFs sharing an RD are overloaded), the PE MUST NOT send the ORF entry and instead warns the operator.
- Operating modes (Section 7.2): **Basic mode** (VRF-level prefix limits only; triggers only when all VRFs sharing the RT exceed limits) and **Granular mode** (optional per-`<RD, source PE>` quotas delivered via NMS/CLI).
- Operators MUST be alarmed on trigger. Withdrawal (`REMOVE` / `REMOVE-ALL`) is strictly manual after root-cause resolution; automatic withdrawal is not defined.

Security and experimental criteria:

- Receivers MUST enforce a per-peer limit on stored VPN Prefix ORF entries and ignore excess entries to prevent CPU/memory DoS from compromised or misconfigured peers.
- Experimental evaluation tracks routing stability/oscillation, CPU/memory savings vs. baseline, filtered route volume, quota tuning, and over-filtering risk across both ORF-capable and legacy peers.
