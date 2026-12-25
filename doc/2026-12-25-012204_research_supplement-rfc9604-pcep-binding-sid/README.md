# Research Supplement: RFC 9604 -- Carrying Binding Label/SID in PCE-Based Networks

- Batch: 21513-b656 (offset-producer-seat)
- Track / Matrix Cells: Track D (D868-D870)
- Workstream: Refs #21513, Refs #18437, Refs #20785
- Primary Source: IETF RFC 9604 (Proposed Standard), "Carrying Binding Label/SID in PCE-Based Networks" (S. Sivabalan, C. Filsfils, J. Tantsura, S. Previdi, C. Li, August 2024) -- https://www.rfc-editor.org/info/rfc9604/

## 1. Executive Summary

RFC 9604 specifies the `TE-PATH-BINDING` TLV extension to PCEP so a Path Computation Client (PCC) and Path Computation Element (PCE) can report, allocate, update, or remove Binding Labels and Binding Segment Identifiers (BSIDs) for Traffic Engineering (TE) policies across MPLS and SRv6 networks.

## 2. TE-PATH-BINDING TLV Schema & Binding Types

1. **Binding Type (BT) Discriminator & Exact Lengths**:
   - **BT = 0 (20-bit MPLS Label)**: `Length = 7` octets (padded to 4-byte alignment; padding excluded from Length per RFC 5440 Section 7.1), with the MPLS label encoded in the first 20 bits.
   - **BT = 1 (32-bit MPLS Label Stack Entry)**: `Length = 8` octets, encoding Label, Traffic Class (TC, RFC 5462), Bottom-of-Stack (S), and TTL per RFC 3032 (receivers MAY override TC, S, and TTL per local policy).
   - **BT = 2 (16-octet SRv6 BSID)**: `Length = 20` octets, carrying a 128-bit IPv6 address representing the SRv6 Binding SID.
   - **BT = 3 (24-octet SRv6 BSID with Behavior & Structure)**: `Length = 28` octets, carrying the 16-octet SRv6 Binding SID, 2-octet Reserved (zero on transmit, ignored on receipt), 2-octet Endpoint Behavior (RFC 8986; `0` means unknown), and 4 single-octet bit-length fields (`LB Length`, `LN Length`, `Function Length`, `Arguments Length`) describing the `LOC:FUNCT:ARG` (`B:N`) decomposition.
2. **Flags & Multi-Binding Support**:
   - **R (Removal, 1 bit)**: Used in `PCRpt` and `PCUpd` messages (ignored elsewhere). `R=1` requests removal of the binding value for the LSP; `R=0` indicates addition or retention. Unassigned flag bits and Reserved fields MUST be `0` on transmit and ignored on receipt.
   - Multiple `TE-PATH-BINDING` TLVs with the same or different `BT` values MAY coexist on a single LSP to support multi-domain or policy-scoped bindings.

## 3. Application to developing-today/code

- Offers a clean tagged-union wire pattern for capability and route-binding identifiers in `developing-today/code`: pair a compact 1-byte type tag (`BT`) with fixed per-variant byte lengths, explicit additive/removal lifecycle flags (`R`), and forward-compatible zero-reserved fields.
