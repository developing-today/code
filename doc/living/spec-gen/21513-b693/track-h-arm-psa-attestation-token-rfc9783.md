# RFC 9783: Arm's Platform Security Architecture (PSA) Attestation Token

- Batch: `21513-b693` (Track H: `H916-H918`)
- Issues: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: [RFC 9783](https://www.rfc-editor.org/info/rfc9783/) -- _Arm's Platform Security Architecture (PSA) Attestation Token_ (H. Tschofenig, S. Frost, M. Brossard, A. Shaw, T. Fossati, Independent Submission Stream, June 2025, Informational)

## 1. Scope and PSA Attester Architecture

RFC 9783 specifies the wire syntax, claim semantics, CBOR/COSE encoding, and verification profiles for Arm's Platform Security Architecture (PSA) Initial Attestation Token, which is an Entity Attestation Token (EAT, RFC 9711) profile for RATS Evidence (RFC 9334).

- **Boot-Time Measurement**: The Main Bootloader measures Target Environments (PSA RoT parameters, updateable PSA RoT, optional Application RoT, NSPE loader) and writes measurements into secure memory (Main Boot State).
- **Run-Time Signing**: The Initial Attestation Service (running in the Secure Processing Environment, SPE) serves requests from the Non-Secure Processing Environment (NSPE), reads Main Boot State, and signs the claims with the Initial Attestation Key (IAK).

## 2. Normative Claims and Legacy Mapping

| Claim                                                                 | New Key | Legacy (`PSA_IOT_PROFILE_1`) | Presence | Constraints                                                                                                                                                                                                                                                        |
| --------------------------------------------------------------------- | ------- | ---------------------------- | -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Nonce (EAT `nonce`)                                                   | `10`    | `-75008`                     | MUST     | Single byte string of `32`, `48`, or `64` bytes (no array notation)                                                                                                                                                                                                |
| Instance ID (EAT `ueid`)                                              | `256`   | `-75009`                     | MUST     | Exactly `33` bytes: leading `0x01` (`RAND`) + 32-byte IAK unique ID                                                                                                                                                                                                |
| Profile Definition (`eat_profile`)                                    | `265`   | `-75000`                     | MUST     | URI string; `tag:psacertified.org,2023:psa#tfm` for TF-M profile                                                                                                                                                                                                   |
| Boot Seed (EAT `bootseed`)                                            | `268`   | `-75004`                     | MAY      | Variable length `8..32` bytes (optional in new profile)                                                                                                                                                                                                            |
| Client ID (`psa-client-id`)                                           | `2394`  | `-75001`                     | MUST     | Signed int: negative (`-2147483648..-1`) = NSPE, positive (`1..2147483647`) = SPE; `0` forbidden                                                                                                                                                                   |
| Security Lifecycle (`psa-security-lifecycle`)                         | `2395`  | `-75002`                     | MUST     | `major[15:8]` + `minor[7:0]`: Unknown (`0x00xx`), Assembly/Test (`0x10xx`), Provisioning (`0x20xx`), Secured (`0x30xx`), Non-PSA RoT Debug (`0x40xx`), Recoverable Debug (`0x50xx`), Decommissioned (`0x60xx`)                                                     |
| Implementation ID (`psa-implementation-id`)                           | `2396`  | `-75003`                     | MUST     | `32`-byte hardware assembly identifier of immutable PSA RoT                                                                                                                                                                                                        |
| Certification Reference (`psa-certification-reference`)               | `2398`  | `-75005`                     | MAY      | String matching `[0-9]{13}-[0-9]{5}` (EAN-13+5; upgraded from EAN-13)                                                                                                                                                                                              |
| Software Components (`psa-software-components`)                       | `2399`  | `-75006`                     | MUST     | Non-empty array of maps: `measurement-type` (`1`, e.g., `BL`/`PRoT`/`ARoT`/`App`/`TS` + optional `_CONFIG`), `measurement-value` (`2`, MUST, `>= 256`-bit hash), `version` (`4`), `signer-id` (`5`, MUST), `measurement-desc` (`6`, Named Information Hash string) |
| Verification Service Indicator (`psa-verification-service-indicator`) | `2400`  | `-75010`                     | MAY      | Text hint (typically URL); Relying Party MUST only contact pre-configured trusted verifiers                                                                                                                                                                        |

- The legacy "No Software Measurements" claim is retired. Verifiers are RECOMMENDED to accept both `PSA_IOT_PROFILE_1` and `tag:psacertified.org,2023:psa#tfm` during migration.

## 3. Baseline and TF-M Profiles

- **CBOR Rules**: MUST be valid CBOR (RFC 8949) using definite-length maps, arrays, and strings; Attesters MAY omit preferred serialization, so Verifiers MUST be variation-tolerant.
- **COSE Wrapper**: MUST use tagged `COSE_Sign1` (tag `18`) for asymmetric keys or tagged `COSE_Mac0` (tag `17`) for symmetric keys (MAC is NOT RECOMMENDED due to key-management overhead). CWT tag `61` is NOT used, and Detached EAT Bundles MUST NOT be sent.
- **TF-M Profile (`tag:psacertified.org,2023:psa#tfm`)**:
  - Receiver MUST accept `ES256`, `ES384`, `ES512` (`COSE_Sign1`) and `HMAC256/256`, `HMAC384/384`, `HMAC512/512` (`COSE_Mac0`); sender MUST emit one of these.
  - Key identification uses Claim-Based Key Identification via Instance ID (or inlined X.509 via `x5chain`, RFC 9360, with full RFC 5280 path and revocation validation).
- **Lifecycle Trust Rule**: A Verifier can only trust reports from the PSA RoT when its major lifecycle state is `SECURED` (`0x3000..0x30ff`) or `NON_PSA_ROT_DEBUG` (`0x4000..0x40ff`).

## 4. IANA Media Types and CoAP Content-Formats

- Reuses `application/eat+cwt` (RFC 9782) with `eat_profile`:
  - CoAP Content-Format **`10003`**: `application/eat+cwt; eat_profile="tag:psacertified.org,2023:psa#tfm"`
  - CoAP Content-Format **`10004`**: `application/eat+cwt; eat_profile="tag:psacertified.org,2019:psa#legacy"`

## 5. Conformance Checklist and Implementation Invariants

1. Enforce definite-length CBOR, tagged `COSE_Sign1 (18)` or `COSE_Mac0 (17)` without CWT tag `61`, and forbid Detached EAT Bundles.
2. Validate mandatory claims (`10`, `256`, `265`, `2394`, `2395`, `2396`, `2399`), rejecting `psa-client-id == 0`, non-`33`-byte or non-`0x01`-prefixed `ueid`, and invalid `nonce` lengths (`!= 32/48/64`).
3. Verify `psa-security-lifecycle` major state is `SECURED` or `NON_PSA_ROT_DEBUG` before trusting PSA RoT claims, and never follow untrusted `psa-verification-service-indicator` URLs.
4. Support unknown-claim tolerance per EAT rules while mapping PSA claims into AR4SI trustworthiness vectors (`configuration`, `executables`, `hardware`, `instance-identity`, `runtime-opaque`, `storage-opaque`).
