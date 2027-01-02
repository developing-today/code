# Track G (G931-G933): Advertising Segment Routing Policies in BGP (RFC 9830)

- **Batch**: `21513-b704` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: [RFC 9830](https://www.rfc-editor.org/info/rfc9830/) -- _Advertising Segment Routing Policies in BGP_ (Proposed Standard, September 2025, IETF IDR WG; S. Previdi, C. Filsfils, K. Talaulikar, Ed., P. Mattes, D. Jain; DOI `10.17487/RFC9830`; updates RFC 9012)

## 1. BGP SR Policy SAFI 73 and Tunnel Encapsulation Encoding (G931)

RFC 9830 introduces **BGP SAFI `73`** (_SR Policy SAFI_) for IPv4 (`AFI=1`) and IPv6 (`AFI=2`) to distribute Segment Routing Policy Candidate Paths (CPs, RFC 9256) to headend routers. BGP performs propagation and best-path selection only; forwarding installation and semantic validation are delegated to the headend's SR Policy Module (SRPM).

- **NLRI Format**: `<NLRI Length (1B) | Distinguisher (4B) | Color (4B, non-zero) | Endpoint (4B IPv4 or 16B IPv6)>`. `NLRI Length` **MUST** be `96` bits (12 octets) for `AFI=1` and `192` bits (24 octets) for `AFI=2`. Next-hop length (`4`, `16`, or `32`) is independent of the SR Policy AFI.
- **Tunnel Encapsulation Attribute (Code `23`)**: **MUST** carry exactly one TLV of **Tunnel Type `15`** (_SR Policy_). Any other Tunnel Type or duplicate SR Policy TLV is malformed and handled via `treat-as-withdraw` (RFC 7606). Non-applicable RFC 9012 sub-TLVs (such as Tunnel Egress Endpoint and Color) **MUST** be ignored.

| Sub-TLV                  | Type          | Cardinality           | Key Fields & Flags                                                                                                                                                                                          |
| ------------------------ | ------------- | --------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Preference               | `12`          | Optional, single      | Length `6`; 4-octet Preference                                                                                                                                                                              |
| Binding SID              | `13`          | Optional, single      | Length `2` (none), `6` (SR-MPLS, labels `0-15` forbidden), or `18` (SRv6); Flags: `S` (bit 0), `I` (bit 1)                                                                                                  |
| ENLP                     | `14`          | Optional, single      | Length `3`; values `1` (IPv4), `2` (IPv6), `3` (both), `4` (none); unrecognized values ignored                                                                                                              |
| Priority                 | `15`          | Optional, single      | Length `2`; 1-octet recomputation priority                                                                                                                                                                  |
| SRv6 Binding SID         | `20`          | Optional, multiple    | Length `18` or `26` (with 8B Behavior + SID Structure); Flags: `S` (0), `I` (1), `B` (2)                                                                                                                    |
| Segment List             | `128`         | Optional, multiple    | 2-octet Length; contains optional single `Weight` (Type `9`, len `6`, non-zero) + Segment sub-TLVs (`Type A`=`1` len `6`; `Type B`=`13` len `18`/`26`; Flags: `V` bit 0, `B` bit 3; `LB+LN+Fun+Arg <= 128`) |
| CP Name / SR Policy Name | `129` / `130` | Optional, single each | 2-octet Length; symbolic name without NULL terminator (recommended <= 255 bytes)                                                                                                                            |

## 2. Color Extended Community Update and Operational Rules (G932)

### Color-Only Steering Flags (Updates RFC 9012)

RFC 9830 defines bits `0-1` (`C` and `O`) of the Color Extended Community Flags field (applicable to AFI/SAFIs `1/1`, `2/1`, `1/4`, `2/4`, `1/128`, `2/128`, `25/70`):

- **Type `0` (`00`)**: Specific Endpoint Match (BGP Next Hop).
- **Type `1` (`01`)**: Specific or Null Endpoint Match (`0.0.0.0` / `::`).
- **Type `2` (`10`)**: Specific, Null, or Any Endpoint Match.
- **Type `3` (`11`)**: Reserved (`SHOULD NOT` send; receivers **MUST** treat as Type `0`).

### Validation, Local Usability, and Propagation

1. **Mandatory Targeting**: Every SR Policy UPDATE **MUST** carry either the `NO_ADVERTISE` community (RFC 1997), at least one IPv4-address-format Route Target (RT) extended community, or both; otherwise it is malformed (`treat-as-withdraw`).
2. **Usability**: Usable locally if `NO_ADVERTISE` is present without RTs, or if at least one RT matches the receiver's 4-octet BGP Identifier (RFC 6286). If an update contains unrecognized/unsupported SR Policy sub-TLVs, it **SHOULD NOT** be considered usable. Transitioning to unusable **MUST** delete the CP from SRPM.
3. **Originator Tie-Break**: Passed to SRPM with Origin ASN and Router-ID resolved in order: Route Origin Community IP -> `ORIGINATOR_ID` -> peer BGP Router-ID.
4. **Propagation**: `NO_ADVERTISE` updates **MUST NOT** be propagated. By default, SR Policy NLRIs **MUST NOT** be propagated to EBGP peers (explicit override required for multi-AS trusted SR domains) and BGP speakers **MUST NOT** alter Tunnel Encapsulation Attribute contents during propagation.

## 3. Error Handling (RFC 7606) and Security (G933)

- **Malformed NLRI / Attribute**: Syntactic errors in Tunnel Encapsulation Attribute or sub-TLVs trigger `treat-as-withdraw`; duplicate single-instance sub-TLVs keep the first instance and ignore subsequent ones (not malformed). Unrecoverable NLRI length errors trigger `AFI/SAFI disable` (when other AFI/SAFIs share the session) or `session reset` (when SR Policy is the sole family).
- **BGP Boundary**: BGP **MUST NOT** perform semantic validation of SRPM-owned fields (such as SID reachability or mixed SR-MPLS/SRv6 segment lists).
- **Trusted SR Domain**: Restrict SAFI `73` peering strictly to trusted nodes within the SR domain to prevent unauthorized steering or topology/SID leakage.

## 4. Verification Checklist

- [ ] Verify NLRI length enforcement (`96` bits IPv4, `192` bits IPv6) and `treat-as-withdraw` when Tunnel Type != `15`, duplicate SR Policy TLVs, or missing both RT and `NO_ADVERTISE`.
- [ ] Verify `SRv6 Endpoint Behavior and SID Structure` enforces `LB + LN + Fun + Arg <= 128` and `B-Flag` is ignored on Segment Type A.
- [ ] Verify Color Extended Community bits `0-1` decode Types `0-2` and coerce Type `3` to Type `0`.
- [ ] Verify default EBGP propagation block and SRPM CP removal when an NLRI transitions from usable to unusable.

## 5. Related Governance

- Fleet scheduler governance and Surface 5 Mac launchd / Surface 4 workflow inventory are tracked in [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md).
