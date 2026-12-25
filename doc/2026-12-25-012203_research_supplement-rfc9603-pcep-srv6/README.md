# Research Supplement: RFC 9603 -- PCEP Extensions for IPv6 Segment Routing (SRv6)

- Batch: 21513-b656 (offset-producer-seat)
- Track / Matrix Cells: Track C (C868-C870)
- Workstream: Refs #21513, Refs #18437, Refs #20785
- Primary Source: IETF RFC 9603 (Proposed Standard), "Path Computation Element Communication Protocol (PCEP) Extensions for IPv6 Segment Routing" (C. Li, P. Kaladharan, S. Sivabalan, M. Koldychev, Y. Zhu, July 2024) -- https://www.rfc-editor.org/info/rfc9603/

## 1. Executive Summary

RFC 9603 extends the Path Computation Element Communication Protocol (PCEP) to support Segment Routing over the IPv6 data plane (SRv6), complementing earlier SR-MPLS PCEP extensions (RFC 8664). It defines a new SRv6 PCEP capability advertisement, a new Path Setup Type (PST) carried in PATH-SETUP-TYPE and PATH-SETUP-TYPE-CAPABILITY TLVs (RFC 8408), and dedicated SRv6-ERO and SRv6-RRO subobjects with strict wire-length validation rules.

## 2. Wire Format, Flags & Strict Validation Matrix

1. **SRv6-ERO Subobject Structure**:
   - Minimum total length is 24 octets and MUST be a multiple of 4 octets; each SRv6-ERO subobject MUST contain at least one of an SRv6-SID (128-bit IPv6 address) or a Node/Adjacency Identifier (NAI).
   - Carries an optional 16-bit Endpoint Behavior field for maintainability and diagnostics, plus optional (MSD-Type, MSD-Value) pairs in capability TLVs padded to 4-octet alignment (padding excluded from Length).
   - Reserved and unassigned flag bits MUST be zero on transmit and ignored on receipt.
2. **SRv6-ERO Flag Field Registry (Section 8.3)**:
   - **S (SID Absent)**: When `S=1`, the SRv6-SID is omitted and the PCC resolves the SID from its SR-DB using the mandatory NAI; `F` MUST be `0`.
   - **F (NAI Absent)**: When `F=1`, the NAI is omitted (`F` MUST be `1` when `NT=0`, else `0`). `S` and `F` MUST NOT both be `1`.
   - **T (SID Structure Present)**: When `T=1`, an optional 8-byte SID Structure (Section 4.3.1.1) is included; `T` MUST be `0` when `S=1` (and ignored if erroneously set with `S=1`).
   - **V (SID Verification)**: Follows RFC 9256 Section 5.1; on failure, the PCC reports an `LSP-ERROR-CODE` TLV with `SID Verification fails` inside the LSP object in a `PCRpt` message.
3. **Deterministic Length Validation (Section 5.2.1)**:
   - `NT=0` (no NAI): `F=1`, `S=0`, `Length=24`.
   - `NT=2` (IPv6 node ID): `F=0`; `Length=24` if `S=1`, else `40`.
   - `NT=4` (IPv6 global adjacency): `F=0`; `Length=40` if `S=1`, else `56`.
   - `NT=6` (IPv6 link-local adjacency): `F=0`; `Length=48` if `S=1`, else `64`.
   - Additional 8 octets apply when `T=1` (with `S=0`).

## 3. Application to developing-today/code

- Provides a rigorous blueprint for TLV and flag-coupled binary decoders in `developing-today/code` (e.g., `id-codec` and protocol wire parsers): pair every mutually exclusive bitflag (`S`/`F`, `T`/`S`) with an explicit `(tag, flags) -> exact_length` validation table and deterministic error reporting.
