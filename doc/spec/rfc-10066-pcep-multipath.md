# RFC 10066: Path Computation Element Communication Protocol (PCEP) Extensions for Signaling Multipath Information

- **Source**: [RFC 10066](https://www.rfc-editor.org/info/rfc10066/) (DOI: `https://doi.org/10.17487/RFC10066`)
- **Status**: Proposed Standard (IETF PCE Working Group, Routing Area)
- **Published**: October 2026
- **Editors**: M. Koldychev, S. Sidor
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

Prior PCEP specifications (RFC 5440, RFC 8231, RFC 9862) restrict each PCEP Label Switched Path (LSP) object to a single Explicit Route Object (ERO) or Record Route Object (RRO). RFC 10066 extends both stateless and stateful PCEP to associate multiple forwarding paths with a single PCEP LSP, enabling:

1. Signaling multiple Segment Lists within a single Segment Routing (SR) Policy Candidate Path (RFC 9256, RFC 9862).
2. Equal-Cost Multipath (ECMP) and Weighted ECMP (W-ECMP) bandwidth splitting across paths.
3. Per-path opposite-direction (reverse) path mapping for bidirectional PM/BFD monitoring and Circuit Style SR Policies (complementing Candidate-Path-level bidirectional association in RFC 10067).
4. Composite Candidate Paths and Per-Flow Candidate Paths steering traffic by color and forwarding class.

## 2. Wire Format and IANA Allocations

### 2.1 `PATH-ATTRIB` Object (Object-Class `45`, Object-Type `1`)

Acts as a mandatory per-path header and separator preceding each ERO or RRO whenever multiple paths are encoded:

- **Flags (32 bits)**:
  - Bits `0-27`: Unassigned (MUST be 0 on transmit, ignored on receipt).
  - Bit `28` (`R`-flag): Reverse path indicator (originates at LSP destination, terminates at LSP source; not installed for load balancing, MAY be used for PM/BFD).
  - Bits `29-31` (`O`-flag): Per-path Operational state (same values as the LSP object O field in RFC 8231).
- **Path ID (32 bits)**: unique non-zero identifier across all forward and reverse paths within a PLSP (`0` denotes unallocated/unreferenced).
- **Optional TLVs**: zero or more per-path TLVs.

### 2.2 PCEP TLVs

| TLV Name                  | Type | Length | Placement     | Key Fields and Semantics                                                                                                                                                                 |
| :------------------------ | :--- | :----- | :------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `MULTIPATH-CAP`           | `60` | `4`    | `OPEN`, `LSP` | 16-bit `Number of Multipaths` (`0` = unlimited; forward primary paths only) + 16-bit Flags: bit 11 `C` (Composite), bit 12 `F` (Forward Class), bit 13 `O` (Oppdir), bit 15 `W` (Weight) |
| `MULTIPATH-WEIGHT`        | `61` | `4`    | `PATH-ATTRIB` | 32-bit unsigned `Weight` (default `1` if TLV/object absent; `0` drains path and marks SR segment list invalid per RFC 9256)                                                              |
| `MULTIPATH-OPPDIR-PATH`   | `63` | `8`    | `PATH-ATTRIB` | 16-bit Reserved + 16-bit Flags (bit 14 `L` Link co-routed, bit 15 `N` Node co-routed) + 32-bit non-zero `Opposite-Direction Path ID`                                                     |
| `MULTIPATH-FORWARD-CLASS` | `76` | `4`    | `PATH-ATTRIB` | 32-bit Flags: bit 0 `T` (MPLS TC type), bits 1-28 Unassigned, bits 29-31 `FC` (3-bit forwarding class `0..7`)                                                                            |

For **Composite Candidate Paths**, each `PATH-ATTRIB` carries a `COLOR` TLV (RFC 9863), an optional `MULTIPATH-WEIGHT` TLV, and an **empty ERO** placeholder (non-empty ERO MUST trigger PCErr). Per-Flow Candidate Paths additionally set both `C` and `F` flags and include `MULTIPATH-FORWARD-CLASS`.

## 3. RBNF Message Extensions

RFC 10066 additively extends RFC 8231 (`PCRpt`, `PCUpd`), RFC 8281 (`PCInitiate`), and RFC 5440 (`PCReq`, `PCRep`) whenever `MULTIPATH-CAP` is negotiated:

- `<intended-path> ::= <ERO> | <PATH-ATTRIB><ERO>[<intended-path-multipath>]`
- `<actual-path> ::= <RRO> | <PATH-ATTRIB><RRO>[<actual-path-multipath>]`
- `PCRep` `<path> ::= <ERO><attribute-list> | <PATH-ATTRIB><ERO><attribute-list>`
- `PCReq` `<reported-path>` allows repeated `<PATH-ATTRIB><RRO>[<BANDWIDTH>]` entries.
- A single path MAY still omit `PATH-ATTRIB` for backward compatibility.

## 4. Normative Procedures and Error Handling

- **Effective Multipath Limit**: PCE MUST NOT return more forward paths than `min(PCE_effective, PCC_effective)`, where a per-LSP `MULTIPATH-CAP` overrides the session `OPEN` value. Reverse paths (`R=1`) do not count against `Number of Multipaths`.
- **Path ID Uniqueness**: Allocated by the LSP owner (PCE if delegated, PCC if local). Multiple paths MAY use `0`, but duplicate non-zero Path IDs within an LSP MUST fail.
- **Opposite-Direction Symmetry**: Many-to-many mappings (multiple `MULTIPATH-OPPDIR-PATH` TLVs) are permitted, but every `(A -> B)` reference MUST have a matching `(B -> A)` reference in the same LSP, and `A` and `B` MUST have opposite `R`-flag values.
- **Mutual Exclusion**: `LOAD-BALANCING` object (RFC 5440) and `MULTIPATH-CAP` TLV (in `LSP`) MUST NOT appear in the same `PCReq`.

### 4.1 IANA PCEP-ERROR Allocations

| Error-Type               | Error-Value | Trigger Condition                                                            |
| :----------------------- | :---------- | :--------------------------------------------------------------------------- |
| `10` (Invalid Object)    | `38`        | Conflicting non-zero Path ID within the same LSP                             |
| `10` (Invalid Object)    | `45`        | Unexpected `PATH-ATTRIB` object without negotiated `MULTIPATH-CAP`           |
| `19` (Invalid Operation) | `21`        | Non-empty ERO received for a composite candidate path                        |
| `19` (Invalid Operation) | `36`        | Exceeded PCC `Number of Multipaths` or unnegotiated per-path TLV capability  |
| `19` (Invalid Operation) | `37`        | `Opposite-Direction Path ID == 0`, asymmetric mapping, or matching `R`-flags |
| `19` (Invalid Operation) | `38`        | Both `LOAD-BALANCING` object and `MULTIPATH-CAP` TLV in the same `PCReq`     |

## 5. Security and Operational Considerations

- **Transport Security**: Activate multipath extensions only over authenticated, encrypted PCEPS/TLS sessions (RFC 8253, RFC 9916, BCP 195 / RFC 9325) within a single administrative domain.
- **State-Amplification Mitigation**: Operators SHOULD configure a non-zero `Number of Multipaths` cap in `MULTIPATH-CAP` to bound PCC forwarding/control state against a compromised PCE.
- **Flow Stability & MTU**: Frequent weight or path churn perturbs TCP/QUIC congestion control and PMTUD; constituent SR Policies of a composite candidate path MUST NOT themselves be composite (bounded recursion per RFC 9256 Section 2.2).
