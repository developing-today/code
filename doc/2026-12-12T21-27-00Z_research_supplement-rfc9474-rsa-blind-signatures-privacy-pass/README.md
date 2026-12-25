# Track B Supplement (B103-B105): RFC 9474 RSA Blind Signatures (RSABSSA) & Privacy Pass Unlinkability

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Cryptography, PKI & Protocols) -- `B103`, `B104`, `B105`
- **Created**: 2026-12-12T21:27:00Z

## 1. Scope & Motivation

RFC 9474 (IRTF CFRG, October 2023) standardizes Chaum-style RSA Blind
Signatures (`RSABSSA`), allowing a server to sign a client-chosen message
without learning the message's contents and without being able to link a later
verified `(input_msg, sig)` pair back to the original signing session. The
resulting signature is a standard RFC 8017 `RSASSA-PSS` signature, making it a
foundational building block for anonymous tokens such as Privacy Pass
(RFC 9578).

## 2. Four-Step Protocol Flow (`B103`)

| Step                                             | Actor  | Operation & Output                                                                                                                                                         |
| ------------------------------------------------ | ------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. `Prepare(msg)`**                            | Client | Prepares `input_msg` (for randomized variants, prepends a fresh 32-byte random prefix to defend against low-entropy message guessing)                                      |
| **2. `Blind(pk, input_msg)`**                    | Client | Encodes `input_msg` with EMSA-PSS and multiplies by a fresh random blinding factor under server public key `pk`; outputs `(blinded_msg, inv)` and sends only `blinded_msg` |
| **3. `BlindSign(sk, blinded_msg)`**              | Server | Computes the raw RSA signature over `blinded_msg` using `sk` without seeing `input_msg`, performs an `RSAVP1` self-check to catch CRT faults before returning `blind_sig`  |
| **4. `Finalize(pk, input_msg, blind_sig, inv)`** | Client | Unblinds `blind_sig` using the locally kept inverse `inv`, verifies the result with standard RFC 8017 `RSASSA-PSS-VERIFY`, and outputs `sig`                               |

## 3. Recommended Variants & Message Randomization (`B104`)

RFC 9474 defines four named SHA-384 suites:

- **Recommended General-Purpose Variants**: `RSABSSA-SHA384-PSS-Randomized`
  and `RSABSSA-SHA384-PSSZERO-Randomized`. Both prepend a 32-byte random
  prefix during `Prepare(msg)` so even low-entropy or predictable application
  messages remain protected against chosen-message attacks.
- **Deterministic Variants**: `RSABSSA-SHA384-PSS-Deterministic` and
  `RSABSSA-SHA384-PSSZERO-Deterministic` omit the 32-byte prefix and are safe
  only when the calling protocol already supplies high-entropy random inputs
  (such as Privacy Pass token nonces under RFC 9578).
- **Non-Interchangeability**: Named variants are not interchangeable across
  clients and issuers because verifier expectations for salt length (`PSS` vs
  `PSSZERO`) and message preparation must match exactly.

## 4. Security Considerations & Operational Guidance (`B105`)

- **CRT Fault Protection**: Servers using Chinese Remainder Theorem (CRT)
  acceleration MUST verify `RSAVP1` on `blind_sig` inside `BlindSign` before
  emitting the response; otherwise a single hardware or fault-injection glitch
  can leak the RSA private key factors.
- **Use Audited Implementations**: Subtle bugs in blinding factor sampling,
  modular inverse handling, or PSS padding verification can silently destroy
  unlinkability or unforgeability; production deployments should rely on
  test-vector-validated libraries rather than bespoke implementations.

## 5. Primary References

- IRTF CFRG RFC 9474 -- RSA Blind Signatures (October 2023):
  https://www.rfc-editor.org/info/rfc9474/
- IETF RFC 9578 -- Privacy Pass Issuance Protocols (June 2024):
  https://www.rfc-editor.org/info/rfc9578/
  | Step | Actor | Operation & Output |
  | --- | --- | --- |
  | **1. `Prepare(msg)`** | Client | Prepares `input_msg` (for randomized variants, prepends a fresh 32-byte random prefix to defend against low-entropy message guessing) |
  | **2. `Blind(pk, input_msg)`** | Client | Encodes `input_msg` with EMSA-PSS and multiplies by a fresh random blinding factor under server public key `pk`; outputs `(blinded_msg, inv)` and sends only `blinded_msg` |
  | **3. `BlindSign(sk, blinded_msg)`** | Server | Computes the raw RSA signature over `blinded_msg` using `sk` without seeing `input_msg`, performs an `RSAVP1` self-check to catch CRT faults before returning `blind_sig` |
  | **4. `Finalize(pk, input_msg, blind_sig, inv)`** | Client | Unblinds `blind_sig` using the locally kept inverse `inv`, verifies the result with standard RFC 8017 `RSASSA-PSS-VERIFY`, and outputs `sig` |
