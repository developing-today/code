# RFC 10013: Entity Attestation Token (EAT) Measured Component

- **Canonical Source**: https://www.rfc-editor.org/info/rfc10013/
- **RFC Number**: 10013
- **Category**: Standards Track (Proposed Standard)
- **Working Group / Area**: RATS (Remote ATtestation ProcedureS) / SEC (Security)
- **Publication Date**: July 2026
- **DOI**: 10.17487/RFC10013
- **Authors**: S. Frost (Arm), T. Fossati (Linaro), H. Tschofenig (University of the Bundeswehr Munich), H. Birkholz (Fraunhofer SIT)
- **Extends**: RFC 9711 (Entity Attestation Token, Section 4.2.16 Measurements claim)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Role in RATS Attestation

RFC 10013 defines a compact CBOR and JSON data model for representing
individual measured components inside an Entity Attestation Token (EAT)
`measurements` claim (RFC 9711 Section 4.2.16). It serves as a lightweight
alternative or complement to Concise Software Identification (CoSWID, RFC 9393) when attesting non-filesystem artifacts such as early-boot firmware
images, runtime integrity checker (RTIC) regions, and CPU configuration
registers.

## 2. Information Model (Section 3, Table 1)

| Field                 | Requirement            | Semantics                                                                                          |
| --------------------- | ---------------------- | -------------------------------------------------------------------------------------------------- |
| Component Name        | REQUIRED               | Identifier for the measured artifact; MUST remain stable across software releases.                 |
| Component Version     | OPTIONAL               | Release version string; Semantic Versioning (SemVer) is RECOMMENDED.                               |
| Digested or Raw Value | REQUIRED               | Either a cryptographic digest of the component or its raw measurement bytes.                       |
| Digest Algorithm      | REQUIRED (if digested) | Hash algorithm identifier from the IANA Named Information Hash Algorithm Registry.                 |
| Authorities           | OPTIONAL               | Cryptographic identifiers of signing authorities for the component (distinct from the EAT signer). |

## 3. CDDL Data Model (Section 4)

The format uses the RFC 9711 `eat.JC<J, C>` generic to maintain structural
parity between JSON (`J`) and CBOR (`C`) encodings.

### 3.1 `measured-component` Map Keys

| JSON Key               | CBOR Key | CDDL Type / Structure                                                  | Notes                                                                                      |
| ---------------------- | -------- | ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| `id`                   | `1`      | `[name: text, ?version: [val: text, ?scheme: coswid.$version-scheme]]` | Required component identity; optional version tuple reuses CoSWID version-scheme socket.   |
| `digested-measurement` | `2`      | `digest = [alg: (int / text), val: JC<b64u, bytes>]`                   | Uses IANA Named Information Hash Algorithm Registry; `int` algorithm ID is RECOMMENDED.    |
| `authorities`          | `3`      | `[+ JC<b64u, bytes>]`                                                  | Non-empty list of public keys, certificates, or thumbprints identifying component signers. |
| `flags`                | `4`      | `JC<bytes8-b64u, bytes8>`                                              | Exact 8-byte (64-bit) profile-defined bitfield.                                            |
| `raw-measurement`      | `5`      | `bytes` (base64url in JSON)                                            | Raw unhashed measurement value; decoders MAY enforce allocation bounds.                    |

### 3.2 EAT Measurement Socket Extensions (Section 4.4)

RFC 10013 plugs into the RFC 9711 EAT `measurements` claim sockets for both
homogeneous and tunneled representations:

- CBOR EAT socket: `$measurements-body-cbor /= mc-cbor / mc-json`
- JSON EAT socket: `$measurements-body-json /= mc-json / text .b64u mc-cbor`

This allows a CBOR EAT to carry either a CBOR or JSON measured component, and
a JSON EAT to carry either a JSON measured component or a base64url-encoded
CBOR measured component.

### 3.3 Profile Enforcement Rule (Section 4.5)

The interpretation of `authorities` (key `3`) and `flags` (key `4`) depends on
the active EAT profile. If an EAT consumer does not recognize the EAT profile
and any measured component in the token contains `authorities` and/or `flags`,
the consumer **MUST reject the EAT**.

## 4. Security and Privacy Considerations (Sections 5-6)

- **Text Sanitization**: Consumers MUST sanitize textual fields (`name`,
  `version`) in accordance with RFC 9839 Section 7 to prevent control-character
  and display-injection attacks.
- **Cryptographic Strength**: Attesters and verifiers MUST use collision-
  resistant hash algorithms from the IANA Named Information Hash Algorithm
  Registry.
- **Allocation Bounds**: Decoders handling `raw-measurement` SHOULD enforce
  strict maximum byte limits to mitigate memory exhaustion.
- **Privacy / Tracking**: Because `Component Name` is stable across releases
  and `Component Version` identifies exact firmware builds, exposing measured
  components can reveal device hardware/software configurations and enable
  cross-session tracking of devices or owners.

## 5. IANA Registrations (Section 7)

| Media Type                            | CoAP Content-Format ID | Reference |
| ------------------------------------- | ---------------------- | --------- |
| `application/measured-component+cbor` | `295`                  | RFC 10013 |
| `application/measured-component+json` | `296`                  | RFC 10013 |

## 6. Implementation Checklist for `developing-today/code`

1. Support both CBOR integer keys (`1`-`5`) and JSON string keys with
   base64url encoding for byte strings.
2. Enforce exact 8-byte length on `flags` and non-empty array validation on
   `authorities`.
3. Enforce RFC 10013 Section 4.5: reject any EAT with an unknown profile if
   `authorities` or `flags` is present in any measured component.
4. Register CoAP Content-Formats `295` (`application/measured-component+cbor`)
   and `296` (`application/measured-component+json`) in content-negotiation
   tables.
5. Sanitize `id.name` and `id.version` per RFC 9839 Section 7 and bound
   `raw-measurement` allocations.
