# RFC 9854: AODV-RPL for Low-Power and Lossy Networks

- **RFC**: [RFC 9854](https://www.rfc-editor.org/info/rfc9854/)
- **Status**: Proposed Standard
- **Published**: October 2025
- **Working Group / Area**: ROLL (Routing Over Low power and Lossy networks) / RTG
- **Authors**: C. E. Perkins, S. V. R. Anand, S. Anamalamudi, B. Liu
- **Tracking**: Refs #21513, Refs #18437, Refs #20785 (Track C, C940-C942)

## 1. Architecture and Mode of Operation

AODV-RPL provides reactive point-to-point (P2P) route discovery in Low-Power
and Lossy Networks (LLNs), supporting both symmetric links and bidirectional
asymmetric links without requiring Destination Advertisement Object (DAO)
messages.

- **RPL Mode of Operation**: Uses `MOP == 4` (P2P Route Discovery Mode of
  Operation).
- **Paired Temporary DODAGs**:
  - `RREQ-Instance`: Rooted at `OrigNode` and propagated toward `TargNode`;
    establishes routing state for `TargNode -> OrigNode` data flow.
  - `RREP-Instance`: Rooted at `TargNode` and propagated back toward
    `OrigNode`; establishes routing state for `OrigNode -> TargNode` data flow.
- **Forwarding Modes**:
  - **Hop-by-Hop (`H=1`)**: Intermediate routers maintain next-hop routing
    table entries.
  - **Source Routing (`H=0`)**: Route paths are accumulated in the Address
    Vector option field with optional prefix compression (`Compr`).

## 2. New RPL DIO Options (Sections 4 and 9)

RFC 9854 registers three new RPL Control Message Options carried in DIO
messages:

| Option Code | Name                      | Key Fields and Semantics                                                                                                                                                                                                                                                      |
| ----------- | ------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0x0B`      | **RREQ**                  | `S` (Symmetric bit, initialized to `1`, cleared to `0` on any asymmetric hop), `H` (1=hop-by-hop, 0=source route), `Compr` (4-bit prefix elision octets when `H=0`), `L` (2-bit lifetime), `RankLimit` (8-bit, `0`=infinity), `Orig SeqNo` (8-bit), optional `Address Vector` |
| `0x0C`      | **RREP**                  | `G` (Gratuitous RREP flag, Section 7), `H` (must match RREQ), `Compr`, `L`, `RankLimit`, `Delta` (6-bit offset added modulo 256 to `RREQ-InstanceID` on local `RPLInstanceID` collision at `TargNode`), optional `Address Vector`                                             |
| `0x0D`      | **ART** (AODV-RPL Target) | `Dest SeqNo` (8-bit), 7-bit `Prefix Length` (`0` denotes full 128-bit address), variable-length `Target Prefix / Address`                                                                                                                                                     |

### 2.1 Instance Lifetime Encoding (`L` Field)

| `L` Value | Instance Lifetime |
| --------- | ----------------- |
| `0x00`    | No explicit limit |
| `0x01`    | 16 seconds        |
| `0x02`    | 64 seconds        |
| `0x03`    | 256 seconds       |

- `REJOIN_REENABLE` default: **15 minutes**.
- Default `RREP_WAIT_TIME`: `1/4` of the `L` duration (`0` when `L == 0`).

### 2.2 ART Cardinality Rules

- Every `RREQ-DIO` MUST contain at least one `ART` option. Intermediate routers
  perform multi-target intersection pruning when forwarding multi-target RREQs.
- Every `RREP-DIO` MUST contain exactly one `ART` option.

## 3. Multicast, Trickle, and Symmetric vs. Asymmetric Reply Handling

- **IANA Link-Local Multicast Address**: `224.0.0.69` (`all-AODV-RPL-nodes`,
  link-local scope).
- **Symmetric Routes (`S=1`)**: `RREP-DIO` is **unicast** back along the
  discovered path without Trickle scheduling.
- **Asymmetric Routes (`S=0`)**: `RREP-DIO` is **multicast** using Trickle
  timer suppression (RFC 6206) to discover a valid reverse path from `TargNode`
  to `OrigNode`.

## 4. Security Considerations (Section 10)

- AODV-RPL relies on the RPL security framework (RFC 6550 Sections 6.1 and 10).
- Preinstalled key mode SHOULD be enabled whenever rogue routers may be present
  in the LLN to prevent bogus DIO injection, forged source-route loops in the
  `Address Vector`, and spoofed Gratuitous RREPs (`G=1`).
