# Research Supplement: RFC 7919 -- Negotiated Finite Field Diffie-Hellman Ephemeral (FFDHE) Parameters for TLS

- **Batch**: `21513-b142` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B187`-`B189`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes TLS negotiated Finite Field Diffie-Hellman Ephemeral (FFDHE) named groups, `supported_groups` extension expansion, safe-prime public-key validation, and Logjam/Raccoon mitigation guidance from [RFC 7919: Negotiated Finite Field Diffie-Hellman Ephemeral Parameters for Transport Layer Security (TLS)](https://datatracker.ietf.org/doc/html/rfc7919).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Named FFDHE Groups & `supported_groups` Extension

- **Five Standardized Safe-Prime Groups**: RFC 7919 expands the TLS `elliptic_curves` extension (RFC 4492) into `supported_groups` and allocates five well-known finite-field DH safe-prime groups: `ffdhe2048(256)`, `ffdhe3072(257)`, `ffdhe4096(258)`, `ffdhe6144(259)`, and `ffdhe8192(260)`.
- **Solving Server-Imposed Weak Groups**: Before RFC 7919 (and TLS 1.3), TLS 1.2 DHE servers unilaterally picked arbitrary DH parameters in `ServerKeyExchange`, exposing clients to weak 512/1024-bit groups (as demonstrated by Logjam) or malicious non-safe primes. Negotiating named FFDHE groups lets clients advertise explicit minimum group strengths and reject unnegotiated weak parameters.
- **TLS 1.3 Integration**: TLS 1.3 (RFC 8446) allows FFDHE strictly via these five RFC 7919 named groups (`ffdhe2048`..`ffdhe8192`), eliminating custom server-chosen DH parameters and protecting against pre-TLS-1.3 Raccoon-style side channels.

### 2.2 Safe-Prime Optimizations & Security Requirements

- **Fast Public-Key Validation (`1 < Y < p - 1`)**: Because every RFC 7919 group uses a known safe prime modulus `p` (where `(p - 1)/2` is also prime), peers can defend against small-subgroup confinement simply by verifying `1 < Y < p - 1` on the peer's public key `Y` (`dh_Ys` / `dh_Yc`) rather than factoring `p - 1` or checking primality online.
- **Ephemeral Key Disposal & Short Exponents**: Forward secrecy relies on promptly discarding ephemeral private exponents after key derivation; implementations using short-exponent optimization with `ffdhe2048` should select an exponent of at least `225` bits.

## 3. Architecture & Operational Guardrails

| Hazard                                                      | Root Cause                                                                                  | Guardrail                                                                                                                                                        |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Downgrade to weak 1024-bit or custom DH parameters          | Enabling legacy TLS 1.2 `TLS_DHE_*` cipher suites with custom or sub-2048-bit DH parameters | Prefer ECDHE (`x25519`, `secp256r1`, `secp384r1`) and, where FFDHE is required for compliance, restrict strictly to RFC 7919 `ffdhe2048`+ (ideally `ffdhe3072`+) |
| Small-subgroup key-recovery attack                          | Skipping peer public-key range validation on received DH shares                             | Enforce `1 < Y < p - 1` on every FFDHE key exchange and never accept arbitrary unverified DH parameters                                                          |
| Cross-connection secret leakage (Raccoon / static DH reuse) | Reusing ephemeral DH private exponents across TLS 1.2 handshakes                            | Generate fresh ephemeral exponents per handshake and migrate endpoints to TLS 1.3                                                                                |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7919: Negotiated Finite Field Diffie-Hellman Ephemeral Parameters for TLS -- IETF Datatracker](https://datatracker.ietf.org/doc/html/rfc7919)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Downgrade to weak 1024-bit or custom DH parameters | Enabling legacy TLS 1.2 `TLS_DHE_*` cipher suites with custom or sub-2048-bit DH parameters | Prefer ECDHE (`x25519`, `secp256r1`, `secp384r1`) and, where FFDHE is required for compliance, restrict strictly to RFC 7919 `ffdhe2048`+ (ideally `ffdhe3072`+) |
  | Small-subgroup key-recovery attack | Skipping peer public-key range validation on received DH shares | Enforce `1 < Y < p - 1` on every FFDHE key exchange and never accept arbitrary unverified DH parameters |
  | Cross-connection secret leakage (Raccoon / static DH reuse) | Reusing ephemeral DH private exponents across TLS 1.2 handshakes | Generate fresh ephemeral exponents per handshake and migrate endpoints to TLS 1.3 |
