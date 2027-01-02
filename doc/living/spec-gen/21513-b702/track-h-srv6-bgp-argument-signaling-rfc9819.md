# Track H (H928-H930): Argument Signaling for BGP Services in SRv6 (RFC 9819)

- **Batch**: `21513-b702`
- **Track / Cells**: Track H (`H928-H930`)
- **Primary Source**: [RFC 9819](https://www.rfc-editor.org/info/rfc9819/) -- _Argument Signaling for BGP Services in Segment Routing over IPv6 (SRv6)_ (Proposed Standard, July 2025, IETF BESS Working Group; K. Talaulikar, K. Raza, J. Rabadan, W. Lin; DOI `10.17487/RFC9819`)
- **Updates**: [RFC 9252](https://www.rfc-editor.org/info/rfc9252/) (_BGP Overlay Services Based on Segment Routing over IPv6 (SRv6)_)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Motivation

An SRv6 Segment Identifier (SID) consists of Locator (`LOC`), Function (`FUNC`), and optional Argument (`ARG`) components (RFC 8986 Section 3.1). For EVPN Broadcast, Unknown Unicast, and Multicast (BUM) traffic using `End.DT2M` with Ethernet Segment Identifier (ESI) Filtering (`Arg.FE2`, supporting multihoming split-horizon per RFC 7432 and E-Tree per RFC 8317), RFC 9252 Section 6.3 originally derived the data-plane SID via a bitwise logical-OR between the SID in the Ethernet A-D per ES route (EVPN Route Type 1) and the SID in the Inclusive Multicast Ethernet Tag route (EVPN Route Type 3).

That bitwise-OR rule silently assumed identical SID bit structures (`LBL`, `LNL`, `FL`, `AL`) across both route types. RFC 9819 removes that restriction, defines explicit offset-based argument encoding, and specifies deterministic ingress PE error handling. The rules also apply to compressed SRv6 `End.DT2M` behavior flavors (RFC 9800) and mixed compressed/uncompressed deployments provided `AL` consistency checks pass (RFC 9819 Section 3).

## 2. Signaling Rules

### 2.1 General SRv6 SID and Argument Advertisement (Section 2)

- For behaviors not supporting arguments, all bits after `FUNC` MUST be zero and `AL` MUST be `0`.
- Whenever an advertised SRv6 Endpoint Behavior supports arguments, the **SRv6 SID Structure Sub-Sub-TLV** (`LBL`, `LNL`, `FL`, `AL`, `TPOS-L`, `TPOS-O`) MUST be included.
- `AL = 0` indicates no argument is accepted; non-zero `AL` specifies the argument bit-width (SHOULD be a multiple of 8 for operational consistency), and all bits beyond `LBL + LNL + FL + AL` MUST be zero.

### 2.2 EVPN Route Type 1 and Route Type 3 Encoding (Sections 3.1-3.2)

- **Ethernet A-D per ES Route (RT1, Section 3.1)**:
  - _ESI Filtering not in use_: SHOULD include BGP Prefix-SID with SRv6 L2 Service TLV, SID `::0`, behavior `End.DT2M`, and SRv6 SID Structure Sub-Sub-TLV with `AL = 0` (and `LBL`/`LNL`/`FL` matching `End.DT2M` structure for RFC 9252 compatibility).
  - _ESI Filtering in use_: MUST include the ESI Filtering `ARG` value at bit offset `LBL + LNL + FL` (e.g., `::aaaa:0:0:0` for `LBL:32, LNL:16, FL:16, AL:16`), behavior `End.DT2M`, and non-zero `AL`.
- **Inclusive Multicast Ethernet Tag Route (RT3, Section 3.2)**:
  - Carries only `LOC:FUNC` in the SRv6 SID Information Sub-TLV with behavior `End.DT2M` and SRv6 SID Structure Sub-Sub-TLV.
  - When ESI Filtering is in use, the egress PE MUST use the same `AL` across all local Ethernet Segments in the same broadcast domain and MUST ensure RT3 `AL` equals the corresponding RT1 `AL`.

## 3. Ingress PE Processing State Machine (Section 3.3)

| RT3 `AL` | Matching RT1 `End.DT2M` SID & `AL`           | Resulting Data-Plane SID                                                                               | Forwarding / Logging Action                                                                       |
| -------- | -------------------------------------------- | ------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- |
| `0`      | Any (ignored)                                | `LOC:FUNC` from RT3; zero all bits after `LBL+LNL+FL`                                                  | Forward normally; ignore RT1 SID and structure                                                    |
| `> 0`    | Missing RT1 `End.DT2M` SID, or RT1 `AL == 0` | `LOC:FUNC` from RT3; zero all bits after `LBL+LNL+FL`                                                  | Forward without ARG; SHOULD log if ESI filtering expected                                         |
| `> 0`    | RT1 `AL > 0` and `RT1.AL != RT3.AL`          | None (configuration mismatch)                                                                          | **MUST NOT forward BUM traffic** for such routes from that ES (loop prevention); SHOULD log error |
| `> 0`    | RT1 `AL > 0` and `RT1.AL == RT3.AL`          | `LOC:FUNC` from RT3 with RT1 `ARG` placed at RT3 offset `LBL+LNL+FL`; zero bits beyond `LBL+LNL+FL+AL` | Forward with composed `LOC:FUNC:ARG` SID                                                          |

### Multi-Bridge-Domain Example (RFC 9819 Figure 7)

Given RT1 for `ESI-1` (`SID: ::aaaa:0:0:0`, `LBL:32, LNL:16, FL:16, AL:16`):

- Bridge Domain 1 RT3 (`SID: 2001:db8:1:fbd1:fbd1:`, `LBL:32, LNL:16, FL:32, AL:16`) -> data-plane SID `2001:db8:1:fbd1:fbd1:aaaa::`.
- Bridge Domain 2 RT3 (`SID: 2001:db8:1:fbd2::`, `LBL:32, LNL:16, FL:16, AL:16`) -> data-plane SID `2001:db8:1:fbd2:aaaa::`.

## 4. Backward Compatibility and Security (Sections 4-6)

- **Backward compatibility**: Bitwise logical-OR (RFC 9252 Section 6.3) remains valid only when RT1 and RT3 advertise identical SID structures; whenever structures differ, Section 3.3 offset composition MUST be used.
- **Transposition Scheme**: RFC 9819 leaves RFC 9252 Section 4 transposition procedures (`TPOS-O`, `TPOS-L`) unchanged.
- **IANA / Security**: No IANA actions; security considerations remain those of RFC 9252.

## 5. Verification Invariants for `developing-today/code`

For protocol parser, bit-field composer, and split-horizon forwarding verification in `developing-today/code`:

1. **Offset-based composition over heterogeneous structures**: Verify that composing `LOC:FUNC` and `ARG` uses RT3's `LBL + LNL + FL` bit offset rather than raw bitwise OR when `RT1.FL != RT3.FL`.
2. **Fail-closed on non-zero `AL` mismatch**: Assert that any pair with `RT3.AL > 0`, `RT1.AL > 0`, and `RT3.AL != RT1.AL` blocks BUM forwarding for that Ethernet Segment and emits a diagnostic error.
3. **Zero-tail normalization**: Verify all bits after `LBL + LNL + FL` (when `AL == 0`) or after `LBL + LNL + FL + AL` (when `AL > 0`) are strictly zeroed in the encoded 128-bit IPv6 address.
4. **Bit-budget bounds**: Reject malformed structures where `LBL + LNL + FL + AL > 128` before attempting bit-shift composition.

## Fleet Schedule & CI Cross-References

- Canonical schedule inventory: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../patch-series-exchange.md)
- Scheduled drift census (`drift census`): [`.github/workflows/drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`17 8 * * *` UTC, `workflow_dispatch`)
- Scheduled docs build (`code book docs`): [`.github/workflows/code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`push` to `main` on scoped paths, `17 7 * * *` UTC, `workflow_dispatch`)
