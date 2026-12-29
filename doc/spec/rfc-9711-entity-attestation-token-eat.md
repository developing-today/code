# RFC 9711: The Entity Attestation Token (EAT)

## Document Metadata

| Field                | Value                                               |
| -------------------- | --------------------------------------------------- |
| RFC Number           | RFC 9711                                            |
| Title                | The Entity Attestation Token (EAT)                  |
| Category             | Standards Track (Proposed Standard)                 |
| Published            | April 2025                                          |
| Authors              | L. Lundblade, G. Mandyam, J. O'Donoghue, C. Wallace |
| Working Group / Area | RATS / Security (SEC)                               |
| Stream               | IETF                                                |
| DOI                  | 10.17487/RFC9711                                    |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9711/            |

## 1. Overview and Scope

RFC 9711 defines the Entity Attestation Token (EAT), a structured, cryptographically protected set of attestation claims produced by an Attester and consumed by a Verifier or Relying Party within the Remote ATtestation procedureS (RATS) Architecture (RFC 9334). An EAT encodes claims describing the hardware, firmware, software, identity, configuration, debug state, location, and measurements of an entity.

EAT is specified in both CBOR Web Token (CWT, RFC 8392) over COSE (RFC 9052) and JSON Web Token (JWT, RFC 7519) over JOSE, with data structures defined normatively in CDDL (RFC 8610, RFC 9165). By sharing a unified claim model and IANA claim registrations across CWT and JWT, EAT supports both constrained embedded/IoT devices and cloud/web-scale attestation pipelines.

## 2. Token Encodings and Core Constraints

- **CWT / COSE encoding**: CBOR-encoded claims map wrapped in COSE cryptographic structures (such as `COSE_Sign1`, `COSE_Mac0`, or `COSE_Encrypt0`). Preferred for constrained devices and binary payloads.
- **JWT / JOSE encoding**: JSON-encoded claims object wrapped in JWS or JWE. Binary byte-string claims (such as `eat_nonce`, `ueid`, `hwmodel`, `bootseed`) are base64url-encoded without padding in JSON.
- **Integer timestamps**: Unlike RFC 8392, EAT disallows floating-point representations for `iat` and defines `time-int = #6.1(int)` in CBOR (integer epoch seconds in JSON) to avoid floating-point parsing complexity on constrained targets.
- **Detached EAT Bundles**: Tagged CBOR structure using CBOR tag `602` (`#6.602`) that pairs a main EAT with detached submodule content referenced by digest, enabling large or separately signed evidence payloads without inflating the primary token.

## 3. Registered EAT Claims (CWT and JWT Registries)

RFC 9711 registers 21 claims across both the IANA CWT Claims and JWT Claims registries:

| Claim Name     | CWT Key | Type / Constraints                                              | Dependencies and Normative Rules                                                                                                                                   |
| -------------- | ------- | --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `eat_nonce`    | 10      | bstr (8..64B CBOR; 8..88B JSON) or array `[2* nonce-type]`      | Minimum 64 bits of entropy; provides freshness against replay                                                                                                      |
| `ueid`         | 256     | bstr (7..33B opaque)                                            | First byte is type: `0x01` RAND (128/192/256-bit), `0x02` IEEE EUI-48/60/64, `0x03` 14-digit IMEI                                                                  |
| `sueids`       | 257     | map `{ + tstr => ueid-type }`                                   | Semi-permanent UEIDs labeled by text key for multi-identity or lifecycle-bound entities                                                                            |
| `oemid`        | 258     | int (IANA PEN), 3B bstr (IEEE MA-L/M/S/CID), or 16B random bstr | Identifies hardware manufacturer; required anchor for hardware-scoped claims                                                                                       |
| `hwmodel`      | 259     | bstr (1..32B opaque)                                            | Requires `oemid` to be present in the same scope                                                                                                                   |
| `hwversion`    | 260     | `[version, ?scheme]` (CoSWID RFC 9393 version scheme)           | Requires `hwmodel` (and transitively `oemid`)                                                                                                                      |
| `uptime`       | 261     | uint (seconds since last boot)                                  | Monotonic count of seconds elapsed since entity boot                                                                                                               |
| `oemboot`      | 262     | bool                                                            | True if entity booted via OEM-authorized secure boot; requires `oemid`                                                                                             |
| `dbgstat`      | 263     | uint enum (`0`..`4`)                                            | `0` enabled, `1` disabled, `2` disabled-since-boot, `3` disabled-permanently (requires `oemid`), `4` disabled-fully-and-permanently; never inherited by submodules |
| `location`     | 264     | map (W3C Geolocation / WGS84)                                   | `latitude` and `longitude` required; optional altitude, accuracy, heading, speed, timestamp, age                                                                   |
| `eat_profile`  | 265     | URI (tstr) or absolute OID (bstr)                               | Identifies a full EAT profile; partial profiles MUST NOT be named here                                                                                             |
| `submods`      | 266     | map `{ + tstr => submod }`                                      | Supports Claims-Set, Nested-Token, or Detached-Submodule-Digest; supports CBOR-in-JSON via `JSON-Selector` (`["JWT"                                                | "CBOR" | "BUNDLE" | "DIGEST", ...]`) and JSON-in-CBOR |
| `bootcount`    | 267     | uint                                                            | Persistent count of boots across entity lifetime                                                                                                                   |
| `bootseed`     | 268     | bstr                                                            | Public random value freshly generated at each boot; MUST NOT be treated as a secret                                                                                |
| `dloas`        | 269     | array of `[registrar_uri, platform_label, ?app_label]`          | Digital Letters of Approval referencing certification records                                                                                                      |
| `swname`       | 270     | tstr                                                            | Human-readable or canonical software component name                                                                                                                |
| `swversion`    | 271     | `[version, ?scheme]`                                            | Software version tuple; requires `swname`                                                                                                                          |
| `manifests`    | 272     | array of `[content_format, payload]`                            | CoAP Content-Format ID paired with manifest payload (e.g., CoSWID, SUIT)                                                                                           |
| `measurements` | 273     | array of `[content_format, payload]`                            | Evidence measurements (e.g., CoSWID RFC 9393)                                                                                                                      |
| `measres`      | 274     | int enum (`1`..`4`)                                             | Attestation result summary: `1` success, `2` fail, `3` not-run, `4` absent                                                                                         |
| `intuse`       | 275     | uint enum (IANA EAT Intended Uses)                              | `1` Generic, `2` Registration, `3` Provisioning, `4` Certificate Issuance, `5` Proof of Possession                                                                 |

## 4. Submodules and Cross-Format Nesting

The `submods` claim models composite devices (such as a Trusted Execution Environment hosting isolated partitions, baseband modems, or attached accelerators). Each submodule entry is one of three forms:

1. **Claims-Set**: An inline map of EAT claims authenticated under the parent token's signature.
2. **Nested-Token**: An independently protected CWT or JWT produced by a separate attester component.
3. **Detached-Submodule-Digest**: One or more `[hash-alg-id, digest]` pairs referencing external evidence carried in a Detached EAT Bundle (CBOR tag `602`).

When nesting CBOR inside JSON, EAT defines `JSON-Selector` two-element arrays tagged with `"JWT"`, `"CBOR"`, `"BUNDLE"`, or `"DIGEST"` so parsers deterministically distinguish token formats without heuristic sniffing. Security-sensitive claims like `dbgstat` do not propagate implicitly from parent to submodule.

## 5. Constrained Device Standard Profile (`urn:ietf:rfc:rfc9711`)

RFC 9711 defines a normative baseline profile identified by `eat_profile = "urn:ietf:rfc:rfc9711"` for constrained implementations:

- **Serialization**: CBOR definite-length encoding with preferred serialization (no indefinite-length containers).
- **COSE Protection**: `COSE_Sign1` only; no Detached EAT Bundles.
- **Signature Algorithms**: ECDSA with SHA-256/384/512 (`ES256`, `ES384`, `ES512`).
- **Key Identification**: `kid` header parameter or `ueid` claim; if both are present, `kid` takes precedence.
- **Freshness**: Single fresh `eat_nonce` per attestation request (array form disallowed in this profile).

## 6. IANA Considerations and Security Properties

- **DEV URN Subtypes (RFC 9039)**: Registers `ueid` and `sueid` under the `urn:dev:` namespace so EAT identifiers can be expressed as standardized device URNs.
- **IANA EAT Intended Uses Registry**: Seeded with values `1` through `5` (`Generic`, `Registration`, `Provisioning`, `Certificate Issuance`, `Proof of Possession`) to prevent cross-protocol token confusion.
- **Privacy and Linkability**: Persistent identifiers (`ueid`, `sueids`, `bootcount`) enable tracking across relying parties; deployments requiring unlinkability SHOULD rely on ephemeral keys, attestation-result mediation (RATS Verifier), or encrypted tokens.
- **Non-Secret Boot Seed**: `bootseed` is explicitly public entropy for correlating observations within a single boot cycle and MUST NOT be used as keying material.

## 7. Implementation Guidance

- Enforce claim dependency checks during verification (`hwmodel` requires `oemid`, `hwversion` requires `hwmodel`, `oemboot` requires `oemid`, `dbgstat == 3` requires `oemid`, `swversion` requires `swname`).
- Reject tokens with `eat_nonce` shorter than 8 bytes or missing freshness bindings when verifying live challenges.
- Validate `intuse` strictly against the relying party's expected workflow to defeat cross-context replay.
- When implementing the `urn:ietf:rfc:rfc9711` profile, verify CBOR preferred definite-length encoding and reject `COSE_Mac0` or detached bundle structures.
