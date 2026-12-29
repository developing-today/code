# RFC 9942: CBOR Object Signing and Encryption (COSE) Receipts

- **RFC:** [RFC 9942](https://www.rfc-editor.org/info/rfc9942/)
- **Title:** CBOR Object Signing and Encryption (COSE) Receipts
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** CBOR Object Signing and Encryption (COSE) WG / Security Area (SEC)
- **Published:** June 2026
- **Authors:** O. Steele (Tradeverifyd), H. Birkholz (Fraunhofer SIT), A. Delignat-Lavaud (Microsoft), C. Fournet (Microsoft)
- **DOI:** `10.17487/RFC9942`
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Scope

RFC 9942 defines **COSE Receipts** -- `COSE_Sign1` (RFC 9052 / STD 96) signed proofs that attest to properties of a **Verifiable Data Structure (VDS)** such as inclusion, append-only consistency, disclosure, or non-inclusion. It defines three new COSE header parameters, establishes IANA registries for VDS algorithms and VDS Proof Types (VDPs), and specifies concrete CBOR encodings for RFC 9162 SHA-256 Binary Merkle Tree inclusion and consistency proofs (`RFC9162_SHA256`).

## 2. New COSE Header Parameters (Section 2 & Section 8.1)

| Name       | Label | CBOR Value Type | Value Registry                            | Description                                                                   |
| ---------- | ----- | --------------- | ----------------------------------------- | ----------------------------------------------------------------------------- |
| `receipts` | `394` | `array`         | --                                        | Priority-ordered sequence of CBOR-encoded Receipts (`[+ bstr .cbor Receipt]`) |
| `vds`      | `395` | `int`           | COSE Verifiable Data Structure Algorithms | Algorithm identifier for the VDS producing VDPs (carried in protected header) |
| `vdp`      | `396` | `map`           | COSE Verifiable Data Structure Proofs     | Map of VDPs keyed by Proof Type label (carried in unprotected header)         |

- Receipts MUST be CBOR-tagged as `COSE_Sign1` (`#6.18`).
- When `receipts` (394) is present, verifiers MUST confirm that the associated `vds` and `vdp` identifiers match registered entries.
- New VDS profiles SHOULD use **detached payloads** (`payload: nil`) so verifiers must recompute the root from the proof rather than trusting an unverified attached payload, and are encouraged to use `typ` (RFC 9596) or CWT Claims (RFC 9597) in protected headers.

## 3. Concrete Profile: `RFC9162_SHA256` (Section 5)

- **VDS Algorithm Identifier:** `1` (`RFC9162_SHA256`, SHA-256 Binary Merkle Tree per RFC 9162 Section 2.1; `0` is Reserved).
- **Inclusion Proof (`vdp` label `-1`, array of `bstr`):**
  - Inner CBOR array: `[ tree-size: uint, leaf-index: uint, inclusion-path: [ + bstr ] ]`.
  - MUST fail if `leaf-index >= tree-size`.
  - **Two-step verification:** (1) Apply inclusion proof to candidate entry bytes to compute the Merkle Tree root (becomes the detached `COSE_Sign1` payload); (2) verify the `COSE_Sign1` signature over that root.
- **Consistency Proof (`vdp` label `-2`, array of `bstr`):**
  - Inner CBOR array: `[ tree-size-1: uint, tree-size-2: uint, consistency-path: [ + bstr ] ]`.
  - Detached payload is the newer Merkle Tree root at `tree-size-2`.
  - **Two-step verification:** (1) Verify the `COSE_Sign1` signature first (abort if invalid); (2) verify the consistency proof against the previous inclusion proof. Implementations are recommended to return a single boolean result.

## 4. Privacy, Security, and IANA Considerations (Sections 6 - 8)

- **Privacy:** Inclusion proofs can leak log length (e.g., total count of logged breach notices); profile authors MUST perform privacy analysis on mandatory header fields.
- **Security:** Inherits RFC 9162 and RFC 9053 security considerations; recommended to align signature hash algorithm with VDS hash (e.g., `ES256` with `RFC9162_SHA256`). Validity periods (`iat`/`nbf`/`exp` via RFC 8392) and revocation/status updates are out of scope.
- **IANA Registries (Specification Required, RFC 8126):**
  - Added `receipts` (`394`), `vds` (`395`), and `vdp` (`396`) to `COSE Header Parameters`.
  - Created `COSE Verifiable Data Structure Algorithms` (`0` Reserved, `1` `RFC9162_SHA256`) and `COSE Verifiable Data Structure Proofs` (`1 / -1` inclusion proofs, `1 / -2` consistency proofs). Every VDS registration MUST have matching proof registrations and the same change controller; each hash variant requires its own registration.
