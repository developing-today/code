# Research Supplement: RFC 9612 -- BFD Reverse Path for MPLS Label Switched Paths (LSPs)

- Batch: 21513-b657 (code-producer-seat)
- Track / Matrix Cells: Track H (H868-H870)
- Workstream: Refs #21513, Refs #18437, Refs #20785
- Primary Source: IETF RFC 9612 (Experimental), "Bidirectional Forwarding Detection (BFD) Reverse Path for MPLS Label Switched Paths (LSPs)" (G. Mirsky, J. Tantsura, I. Varlashkin, M. Chen, July 2024) -- https://www.rfc-editor.org/info/rfc9612/

## 1. Executive Summary

RFC 9612 defines an extension to MPLS Label Switched Path (LSP) echo requests introducing the `BFD Reverse Path TLV`, enabling an ingress BFD system to instruct the remote egress BFD peer to transmit BFD Control packets back over a specified reverse LSP rather than an unconstrained IP return path.

## 2. Congruence, TLV Binding & DoS Bounds

1. **Eliminating Asymmetric False Positives**:
   - When BFD monitors a unidirectional MPLS LSP but BFD Control packets return over an unrelated IP path, a failure on the return path causes false-positive failure detection on a healthy forward LSP.
   - Carrying a `BFD Reverse Path TLV` alongside the `BFD Discriminator TLV` in the LSP echo request pins the reverse BFD control path so it is congruent with (or explicitly engineered alongside) the forward path.
2. **Sub-TLV Composition & Resource Exhaustion Mitigation (Section 3.1)**:
   - The `BFD Reverse Path TLV` carries non-multicast target FEC sub-TLVs identifying the desired reverse path.
   - Because an attacker could craft a `BFD Reverse Path TLV` with an inflated number of sub-TLVs to exhaust parser CPU/memory, RFC 9612 mandates that implementations MUST limit the number of included sub-TLVs, specifying a default cap of **128** sub-TLVs (with optional operator configurability).

## 3. Application to developing-today/code

- Applies directly to liveness probes and health-check protocols in `developing-today/code` (e.g., peer/relay heartbeat paths in `id-sync` and `hosted-worker`): distinguish forward-path vs. return-path failures by pinning or tagging probe return routes, and enforce strict default upper bounds (such as 128 items) on nested TLV/route-hop lists during untrusted packet parsing.
