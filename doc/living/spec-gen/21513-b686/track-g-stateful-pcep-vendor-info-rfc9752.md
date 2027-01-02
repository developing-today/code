# Track G (G907-G909): Conveying Vendor-Specific Information in Stateful PCEP (RFC 9752)

- Batch: `21513-b686` (`primary-producer-seat`)
- Continuation Target: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- Primary Source: [RFC 9752: Conveying Vendor-Specific Information in the Path Computation Element Communication Protocol (PCEP) Extensions for Stateful PCE](https://www.rfc-editor.org/info/rfc9752/) (C. Li, H. Zheng, S. Sivabalan, S. Sidor, Z. Ali, IETF PCE WG, April 2025, Proposed Standard; updates RFC 7470)

## 1. G907: Stateful PCEP Message RBNF Extensions and PEN Registry Update

RFC 9752 extends the stateless Vendor Information object facility from RFC 7470 into stateful PCEP messages (RFC 8231 and RFC 8281) and updates RFC 7470 to reference IANA's **Private Enterprise Numbers (PENs)** registry (RFC 9371, replacing the legacy RFC 2578 citation).

- **Optional `<vendor-info-list>`**: Multiple `VENDOR-INFORMATION` objects (potentially carrying distinct Enterprise Numbers) MAY appear in a single stateful PCEP message:
  - **PCRpt (RFC 8231 Section 6.1)**: `<state-report> ::= [<SRP>] <LSP> <path> [<vendor-info-list>]`
  - **PCUpd (RFC 8231 Section 6.2)**: `<update-request> ::= <SRP> <LSP> <path> [<vendor-info-list>]`
  - **PCInitiate (RFC 8281 Section 5.1)**: `<PCE-initiated-lsp-instantiation> ::= <SRP> <LSP> [<END-POINTS>] <ERO> [<attribute-list>] [<vendor-info-list>]`
- **Authoritative Text Precedence (Section 1.2)**: RBNF (RFC 5511) is illustrative; normative descriptive text governs in any divergence.
- **Object-Scoped TLV Usage (Section 3)**: `VENDOR-INFORMATION-TLV` may continue to be embedded inside stateful PCEP objects (including `SRP` and `LSP` objects) per RFC 7470 Section 3.

## 2. G908: Backward Compatibility, Manageability, and Congestion Control

- **Unknown Object & Unsupported Enterprise Number Handling (Section 2)**:
  - Legacy implementations that do not recognize `VENDOR-INFORMATION` follow RFC 8231 and RFC 8281 unknown-object rules.
  - Implementations supporting `VENDOR-INFORMATION` that receive an unsupported Enterprise Number MUST ignore the object per RFC 7470 Section 2.
- **Congestion & Operational Guardrail (Section 4.6)**: A PCEP speaker SHOULD NOT include vendor-specific information in stateful PCEP messages if it believes the peer does not support it, mitigating control-plane congestion (RFC 7470 Section 6.6). Multi-LSP encoding deduplication is explicitly out of scope.
- **YANG & IANA Scope (Sections 4.2, 5)**: Standard PCEP YANG modules omit proprietary payload schemas but may be augmented to report `VENDOR-INFORMATION` object/TLV usage and Enterprise Numbers. RFC 9752 defines no new IANA actions.

## 3. G909: Transport Security and Covert-Channel Risk Mitigation

- **Authenticated & Encrypted Transport (Section 6)**: Stateful PCEP vendor-information extensions are RECOMMENDED to run exclusively over authenticated, encrypted PCEP-over-TLS sessions (PCEPS, RFC 8253) adhering to BCP 195 (RFC 8996 and RFC 9325).
- **Covert-Channel Monitoring**: Arbitrary proprietary payloads in `VENDOR-INFORMATION` objects or TLVs can be abused as covert channels by compromised PCEP speakers. Operators MUST monitor PCEP sessions for unexpected vendor-information usage, maintain visibility into authorized decoding schemas, and enforce software integrity/authentication for PCEP speaker installations and upgrades.

## 4. Conformance Checklist

1. Accept optional `<vendor-info-list>` on `PCRpt`, `PCUpd`, and `PCInitiate` instantiation messages while preserving RFC 8231/8281 parsing order.
2. Ignore `VENDOR-INFORMATION` objects whose Enterprise Number (RFC 9371 PEN) is unsupported without tearing down the PCEP session.
3. Suppress sending vendor-specific objects to peers not known to support them to prevent stateful PCEP congestion.
4. Require PCEPS TLS (RFC 8253 / BCP 195) and log Enterprise Numbers observed on stateful PCEP sessions for covert-channel auditing.

## 5. Fleet Schedule & Drift-Governance Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (Fields contract L54–L65 per `#4988`; Surface 4 GitHub Actions schedules L732–L841 verified 95/96 matched across 190 `.github/workflows/*.yml` files at `fd5b624c1a70` (`.github/workflows/id-mark-assets.yml` pending registry addition)).
- **Scheduled drift & docs verification workflows**: [`.github/workflows/drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`), [`.github/workflows/code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, cron `17 7 * * *`, `workflow_dispatch`).
