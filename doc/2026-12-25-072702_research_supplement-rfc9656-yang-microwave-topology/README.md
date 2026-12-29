# Research Supplement: RFC 9656 -- A YANG Data Model for Microwave Topology

- **Track / Cells**: Track E (`E883-E885`)
- **Batch**: `21513-b668` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: S. Mansfield (Ed.), J. Ahlberg, M. Ye, X. Li, and D. Spreafico, _A YANG Data Model for Microwave Topology_, IETF RFC 9656, Proposed Standard, September 2024, https://www.rfc-editor.org/info/rfc9656/ (DOI: `10.17487/RFC9656`)

## 1. Summary of Primary Source

RFC 9656 (Common Control and Measurement Plane Working Group, Routing Area) defines the `ietf-microwave-topology` YANG 1.1 data model (`prefix mwt`, namespace `urn:ietf:params:xml:ns:yang:ietf-microwave-topology`) to represent point-to-point microwave and millimeter-wave radio links, their supporting carriers, and their termination points in a network topology.

Key structural elements:

- **Layered Topology Augmentation**: Augments `ietf-te-topology` (RFC 8795) and `ietf-network` / `ietf-network-topology` (RFC 8345), reusing `ietf-microwave-types` (RFC 8561). Higher-layer client topologies (such as Layer 2 Ethernet per RFC 8944) reference the microwave layer via `supporting-network`, `supporting-node`, `supporting-link`, and `supporting-termination-point`.
- **Radio Links vs. Carriers**: Models a Radio Link Terminal Point (`microwave-rltp`) aggregating constituent Carrier Termination Points (`microwave-ctp`) via `bundled-links` and `rlt-mode` (`num-bonded-carriers` and `num-protecting-carriers`, e.g., `2+0` bonded or `1+1` protected).
- **Carrier Telemetry & Config**: Exposes writable frequency configuration (`tx-frequency`, `channel-separation`) alongside read-only operational telemetry (`actual-rx-frequency`, `actual-tx-cm`, `actual-snir`, `actual-transmitted-level`, and `mw-bandwidth`).
- **Controller Interface & Security**: Targets the Provisioning Network Controller (PNC) to Multi-Domain Service Coordinator (MDSC) boundary (RFC 8453) over NETCONF/SSH (RFC 6241/6242) or RESTCONF/TLS 1.3 (RFC 8040/8446) with NACM access control (RFC 8341), highlighting `rlt-mode`, `tx-frequency`, and `channel-separation` as write-sensitive nodes.

## 2. Design Takeaways for `developing-today/code`

1. **Multi-Layer Dependency Modeling**: Using explicit `supporting-link` and `supporting-termination-point` references separates physical/transport health from logical overlay edges. Fleet and mesh topology registries can propagate physical link degradation (e.g., adaptive coding/modulation or bandwidth drops) upward to overlay path selection without coupling schemas.
2. **Clear Config-vs-Operational State Boundaries**: Marking RF telemetry (`actual-snir`, `actual-tx-cm`, `mw-bandwidth`) as `config false` while guarding writable mode and channel leaves with fine-grained RBAC mirrors best practice for declarative infrastructure specs and fleet control planes.
3. **Explicit Bonded vs. Protected Link Modes**: Modeling `(num-bonded-carriers, num-protecting-carriers)` as structured attributes cleanly distinguishes capacity aggregation (`2+0`) from standby redundancy (`1+1`) for multi-homed or bonded transport links.

## 3. Verification & Caveats

- Producer-authored docs-only research supplement (`compiled_by_producer: false`).
- Landing verification: confirm Markdown renders cleanly, all URLs resolve, and `git diff --check` passes with no stray whitespace or non-ASCII characters.
