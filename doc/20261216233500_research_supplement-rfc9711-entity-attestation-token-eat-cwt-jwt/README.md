# RFC 9711: The Entity Attestation Token (EAT) Framework for CWT and JWT

- **Track / Matrix Cells**: Track B (`B361`-`B363`)
- **Batch**: `21513-b273` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [RFC 9711: The Entity Attestation Token (EAT)](https://www.rfc-editor.org/info/rfc9711/)
  - [RFC Editor CBOR Subject Index](https://www.rfc-editor.org/subjects/cbor/)

## 1. Framework Role in RATS Attestation

RFC 9711 (Proposed Standard, April 2025) defines the Entity Attestation Token (EAT), a framework for representing attestation-oriented Claims-Sets about hardware, firmware, or software entities. Rather than prescribing a single rigid token format, EAT builds directly on CBOR Web Tokens (CWT, RFC 8392) and JSON Web Tokens (JWT, RFC 7519) so an attester can emit Evidence to a verifier, and a verifier can emit Attestation Results to a relying party using standardized claim semantics.

## 2. Token Encodings, Keys, and Protection Requirements

| Property                | Normative Rule in RFC 9711                                                                                                                                                                                                                                |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Base Formats            | Every EAT in RFC 9711 is either a CWT (CBOR) or a JWT (JSON) carrying a Claims-Set.                                                                                                                                                                       |
| Claim Identifiers       | Each claim defines both a unique text string name and an integer key; CBOR-encoded EATs MUST use integer keys exclusively.                                                                                                                                |
| Security Protection     | An EAT MUST carry authenticity and integrity protection (provided by COSE for CWT or JOSE for JWT).                                                                                                                                                       |
| Protocol Identification | Enclosing protocols identify EAT payloads via media types (e.g., HTTP `Content-Type`) or CBOR tags.                                                                                                                                                       |
| CDDL Extension Sockets  | Top-level sockets `$CBOR-Tagged-Token`, `$EAT-CBOR-Untagged-Token`, and `$EAT-JSON-Token-Formats` (per RFC 8610 / RFC 9165) allow future IETF Standards Action token formats (including unsecured CWT/JWT Claims-Sets when transport provides integrity). |

## 3. Claim Categories and Verifier Boundaries

EAT claims capture entity identity and posture -- including processor/chip make and model, software measurements, device configuration and boot state, and environmental properties (such as location) -- while imposing no minimum hardware security defense requirement on an entity. Relying parties and verifiers evaluate trustworthiness by combining EAT Evidence with signed Endorsements vouching for the attester's claim-collection and signing capabilities.

## 4. Adoption Checklist

- Enforce integer-only map keys when decoding CBOR EATs and reject string-keyed CBOR claim maps.
- Distinguish untrusted attester Evidence from verifier-signed Attestation Results via explicit profile rules and issuer trust stores.
- Validate COSE/JOSE signature integrity before parsing nested claim structures or software measurement payloads.
  | Property | Normative Rule in RFC 9711 |
  |---|---|
  | Base Formats | Every EAT in RFC 9711 is either a CWT (CBOR) or a JWT (JSON) carrying a Claims-Set. |
  | Claim Identifiers | Each claim defines both a unique text string name and an integer key; CBOR-encoded EATs MUST use integer keys exclusively. |
  | Security Protection | An EAT MUST carry authenticity and integrity protection (provided by COSE for CWT or JOSE for JWT). |
  | Protocol Identification | Enclosing protocols identify EAT payloads via media types (e.g., HTTP `Content-Type`) or CBOR tags. |
  | CDDL Extension Sockets | Top-level sockets `$CBOR-Tagged-Token`, `$EAT-CBOR-Untagged-Token`, and `$EAT-JSON-Token-Formats` (per RFC 8610 / RFC 9165) allow future IETF Standards Action token formats (including unsecured CWT/JWT Claims-Sets when transport provides integrity). |
