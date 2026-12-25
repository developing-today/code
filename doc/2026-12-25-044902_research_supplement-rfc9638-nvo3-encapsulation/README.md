# Research Supplement: RFC 9638 -- NVO3 Encapsulation Considerations

- **Batch**: `21513-b663` (`code-producer-seat`)
- **Track / Cells**: Track C (`C877-C879`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: IETF RFC 9638, _Network Virtualization over Layer 3 (NVO3) Encapsulation Considerations_ (Informational, September 2024) -- https://www.rfc-editor.org/info/rfc9638/
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`); awaiting integrator review and source-link verification.

## 1. Scope and Specification Summary

RFC 9638 documents the IETF NVO3 Working Group's design analysis comparing three UDP/IP overlay encapsulations -- Geneve (RFC 8926), Generic UDP Encapsulation (GUE), and VXLAN-GPE -- for carrying virtualized network traffic over IP underlays with OAM, extensibility, and security considerations.

Key framing and header trade-offs highlighted in RFC 9638:

- **Base header size and total length (Appendix A.1)**: Geneve and VXLAN-GPE use an 8-octet base header while GUE uses a 4-octet base header. Both Geneve and GUE carry a total encapsulation Length field, enabling transit devices to skip over optional extensions without parsing them.
- **Critical extension signaling**: Geneve defines a `C` bit indicating whether critical options are present; if an endpoint cannot process a critical option, it MUST discard the packet rather than silently ignoring unsupported semantics.
- **Virtual Network Identifier (VNI) sizing (Section 6.9, Appendix A.3.1)**: Geneve and VXLAN-GPE carry a 24-bit VNI in the base header (matching deployed implementations), whereas GUE supports a 32-bit VNID via an optional extension; RFC 9638 notes that larger identifiers (e.g., for telemetry) can be carried via extensions.
- **Next Protocol registries (Appendix A.3.2)**: Geneve uses a 16-bit IEEE Ethertype field, GUE uses an 8-bit IANA IP protocol number, and VXLAN-GPE uses an 8-bit VXLAN-GPE-specific registry gated by a `P` presence bit.
- **Hardware and transit applicability (Section 2)**: Evaluates NIC offloads for software NVEs, switch-chip gateways, and transit devices participating in OAM.

## 2. Architectural Relevance to `developing-today/code` (`pkgs/id`)

For `pkgs/id` overlay framing, wire-envelope evolution, and relay transit handling:

1. **Skip-ahead length fields**: Including an explicit total-header length in extensible wire envelopes allows relays and transit nodes to forward packets without understanding every option.
2. **Must-understand critical flags**: Adopting a Geneve-style critical-option flag (`C` bit) prevents silent downgrade or misinterpretation when newer `pkgs/id` nodes introduce mandatory security or routing extensions.
3. **Clean extension registries**: Separating fixed fast-path identifiers from optional TLV extensions keeps base headers compact while preserving room for telemetry and future capabilities.

## 3. Verification and Follow-Up Checklist

- Confirm https://www.rfc-editor.org/info/rfc9638/ resolves and matches the September 2024 Informational RFC.
- Ensure no forbidden auto-closing issue tokens appear in commit messages or prose.
- Track review of `id-sync` envelope extension skip-length and critical-flag invariants under `#21513`.
