# Track B Supplement (B91-B93): RFC 9380 Hashing to Elliptic Curves, expand_message & Domain Separation Tags

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Applied Cryptography & Security Protocols) -- `B91`, `B92`, `B93`
- **Created**: 2026-12-12T16:50:00Z

## 1. Scope & Motivation

Protocols such as BLS signatures, Verifiable Random Functions (VRFs),
Oblivious Pseudorandom Functions (OPRFs), and Password-Authenticated Key
Exchange (PAKE) must deterministically map arbitrary byte strings onto elliptic
curve points. Ad-hoc "try-and-increment" (hunt-and-peck) rejection sampling
leaks timing side channels (as exploited in the Dragonblood attacks). RFC 9380
(IRTF CFRG, August 2023) standardizes constant-time hash-to-curve algorithms
and mandatory domain separation.

## 2. `hash_to_curve` vs `encode_to_curve` & Constant-Time Mapping (`B91`)

| Construction                       | Internal Pipeline                                                                                   | Output Distribution & Security Property                                                                                                             |
| ---------------------------------- | --------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`hash_to_curve(msg)`**           | `hash_to_field(msg, 2)` -> two `map_to_curve` calls -> point addition `Q0 + Q1` -> `clear_cofactor` | **Indifferentiable from a random oracle** (uniform distribution over the prime-order subgroup)                                                      |
| **`encode_to_curve(msg)`**         | `hash_to_field(msg, 1)` -> single `map_to_curve` call -> `clear_cofactor`                           | **Non-uniform** (covers only a subset of curve points); faster, suitable only when protocol proofs do not require random-oracle indifferentiability |
| **Try-and-Increment (Deprecated)** | Hash `msg                                                                                           |                                                                                                                                                     | counter`until valid`x`-coordinate | **NOT RECOMMENDED** by RFC 9380 -- variable iteration count leaks input-dependent timing |

- For curves with cofactor `h > 1` (such as Curve25519/Edwards25519 or
  BLS12-381), `clear_cofactor` is mandatory to guarantee the resulting point
  lies in the prime-order subgroup.

## 3. `hash_to_field` & `expand_message_xmd` vs `expand_message_xof` (`B92`)

To map arbitrary byte strings into uniform finite field elements without modulo
bias, `hash_to_field` expands the input to `L` bytes per field element (adding
security parameter `k` bits of excess entropy before reduction modulo `p`):

- **`expand_message_xmd`** (Message Digest): Uses a fixed-output cryptographic
  hash function (e.g., SHA-256 or SHA-512) in a counter-mode construction
  starting with a zero-padded block `Z_pad` to prevent prefix collisions and
  length-extension issues.
- **`expand_message_xof`** (Extendable-Output Function): Uses a sponge XOF
  (e.g., SHAKE128 or SHAKE256) directly with length-prefixed `msg` and
  `DST_prime` framing.
- Both expanders enforce a strict output length bound and incorporate the
  domain separation tag into every derived block.

## 4. Mandatory Domain Separation Tags (DST) (`B93`)

- **Cross-Protocol Independence**: RFC 9380 mandates that applications
  instantiating multiple independent `hash_to_curve` or `encode_to_curve`
  instances -- whether on the same curve or across different curves -- **MUST**
  supply distinct Domain Separation Tags (DSTs).
- **DST Length & Encoding**: Standard DSTs are up to 255 bytes (longer DSTs are
  compressed via `H("H2C-OVERSIZE-DST-" || DST)`), formatted with a trailing
  1-byte length (`DST_prime = DST || I2OSP(len(DST), 1)`).
- **Recommended Format**: Include protocol name, version, ciphersuite ID, and
  purpose (for example, `QUUX-V01-CS02-with-expander-SHA256-128`) so outputs
  cannot collide across protocol upgrades or distinct roles.

## 5. Primary References

- RFC 9380 -- Hashing to Elliptic Curves (IRTF CFRG, August 2023):
  https://www.rfc-editor.org/info/rfc9380/
- IETF Datatracker -- RFC 9380 History & Specification Record:
  https://datatracker.ietf.org/doc/rfc9380/history/
  | Construction | Internal Pipeline | Output Distribution & Security Property |
  | --- | --- | --- |
  | **`hash_to_curve(msg)`** | `hash_to_field(msg, 2)` -> two `map_to_curve` calls -> point addition `Q0 + Q1` -> `clear_cofactor` | **Indifferentiable from a random oracle** (uniform distribution over the prime-order subgroup) |
  | **`encode_to_curve(msg)`** | `hash_to_field(msg, 1)` -> single `map_to_curve` call -> `clear_cofactor` | **Non-uniform** (covers only a subset of curve points); faster, suitable only when protocol proofs do not require random-oracle indifferentiability |
  | **Try-and-Increment (Deprecated)** | Hash `msg || counter` until valid `x`-coordinate | **NOT RECOMMENDED** by RFC 9380 -- variable iteration count leaks input-dependent timing |
