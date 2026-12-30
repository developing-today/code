# Research Supplement: RFC 9613 -- Requirements for MPLS Network Actions (MNAs)

- Batch: 21513-b658 (offset-producer-seat)
- Track / Matrix Cells: Track I (I868-I870)
- Workstream: Refs #21513, Refs #18437, Refs #20785
- Primary Source: IETF RFC 9613 (Informational), "Requirements for Solutions that Support MPLS Network Actions (MNAs)" (M. Bocci, Ed., S. Bryant, J. Drake, August 2024) -- https://www.rfc-editor.org/info/rfc9613/

## 1. Executive Summary

RFC 9613 defines the interoperability and architectural requirements for MPLS Network Actions (MNAs) -- extensions that carry Network Action Indicators (NAIs) and Ancillary Data (in-stack or post-stack) inside MPLS labeled packets so transit Label Switching Routers (LSRs) or terminating Label Edge Routers (LERs) can execute per-hop or edge forwarding, telemetry, and maintenance actions.

## 2. Structural & Scope Constraints

1. **In-Stack vs. Post-Stack Ancillary Data**:
   - Ancillary data may accompany data traffic only, control/maintenance information only, or both along an LSP.
   - RFC 9613 constrains the size of in-stack ancillary data and per-hop post-stack data (PSD) because transit LSRs must parse and process them within hardware Readable Label Depth (RLD) limits.
   - Section 3.1 (Requirement 9) requires MNA solutions to avoid adding unnecessary Label Stack Entries (LSEs) to the Network Action Sub-Stack (NAS), making efficient bit-packing mandatory.
   - RFC 9613 deliberately does not prescribe fixed ordering between Post-Stack Data and other post-stack headers such as a Control Word or Associated Channel Header (ACH).
2. **Scope & Security Accountability**:
   - Every network action explicitly defines its Scope (the set of nodes -- ingress-to-egress, hop-by-hop, or select transit nodes -- that should execute it).
   - Individual MNA solution specifications (such as the subsequent framework in RFC 9789) MUST address all security considerations introduced by their specific encoding and alert mechanism.

## 3. Application to developing-today/code

- Informs extensible packet-header and relay-directive design in `developing-today/code`: separate compact fixed-budget in-header indicators (parsed by every transit hop within a strict readable depth) from optional post-header ancillary blocks, and declare execution scope explicitly per directive.
