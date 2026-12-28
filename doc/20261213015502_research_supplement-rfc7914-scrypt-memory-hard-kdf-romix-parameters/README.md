# Research Supplement: RFC 7914 `scrypt` Memory-Hard Key Derivation Function

- **Batch**: `21513-b88` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B115`-`B117`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement summarizes [RFC 7914: The scrypt Password-Based Key Derivation Function](https://www.rfc-editor.org/info/rfc7914/) (Percival & Josefsson, August 2016). It documents the exact algorithmic pipeline (`PBKDF2-HMAC-SHA256` -> `scryptROMix` / `scryptBlockMix` over `Salsa20/8 Core` -> `PBKDF2-HMAC-SHA256`), parameter constraints (`N`, `r`, `p`), memory footprint math (`128 * N * r` bytes), and operational security guardrails for password storage and key derivation.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Top-Level `scrypt` Pipeline (RFC 7914 Section 6)

Given passphrase `P`, salt `S`, CPU/memory cost `N`, block size `r`, parallelization `p`, and desired derived key length `dkLen`:

1. **Initial Expansion**: Compute `B = PBKDF2-HMAC-SHA256(P, S, c=1, dkLen = p * 128 * r)`, partitioning `B` into `p` independent blocks `B[0] .. B[p-1]`, each of length `128 * r` octets.
2. **Memory-Hard Mixing (`scryptROMix`)**: Independently apply `B[i] = scryptROMix(r, B[i], N)` for each `i` in `0 .. p-1`.
3. **Final Extraction**: Concatenate the mixed blocks `B'` and output `DK = PBKDF2-HMAC-SHA256(P, B', c=1, dkLen)`.

### 2.2 `scryptBlockMix` (RFC 7914 Section 4)

`scryptBlockMix` transforms a `128 * r`-octet vector treated as `2 * r` chunks of 64 octets (`B[0] .. B[2*r - 1]`):

- Initialize `X = B[2*r - 1]`.
- For `i = 0` to `2*r - 1`: set `T = X xor B[i]`, `X = Salsa20/8(T)`, and `Y[i] = X`.
- Output the interleaved permutation `(Y[0], Y[2], ..., Y[2*r - 2], Y[1], Y[3], ..., Y[2*r - 1])`.

### 2.3 `scryptROMix` and Memory Footprint (RFC 7914 Section 5)

`scryptROMix` forces sequential generation of an `N`-entry table `V[0 .. N-1]` (each entry `128 * r` octets) followed by `N` data-dependent pseudorandom lookups:

1. **Sequential Fill**: `X = B`; for `i = 0 .. N-1`, store `V[i] = X` and update `X = scryptBlockMix(X)`.
2. **Random-Access Mixing**: For `i = 0 .. N-1`, compute `j = Integerify(X) mod N` (where `Integerify` interprets the final 64-octet chunk `B[2*r - 1]` as a little-endian integer), then set `X = scryptBlockMix(X xor V[j])`.
3. **RAM Requirement**: Each parallel lane requires **`128 * N * r` bytes** for `V`. For example, `N = 2^15 (32768), r = 8` requires `128 * 32768 * 8 = 33,554,432` bytes (32 MiB) per lane.

### 2.4 Normative Parameter Bounds

- `N` MUST be `> 1`, a **power of 2**, and `< 2^(128 * r / 8)`.
- `r` and `p` MUST be positive integers satisfying `r * p < 2^30` (so `p * 128 * r` stays within PBKDF2-HMAC-SHA256's `(2^32 - 1) * 32` octet limit).
- `dkLen` MUST be `<= (2^32 - 1) * 32` octets.

## 3. Operational Pitfalls & Security Guardrails

| Hazard                                                  | Impact                                                                                                            | Guardrail                                                                                                                                    |
| ------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| Unbounded user-supplied `N`/`r`/`p` during verification | Denial-of-service OOM (`128 * N * r` allocation) or CPU exhaustion                                                | Enforce strict upper bounds on `N`, `r`, `p` and total `128 * N * r * p` memory before allocating                                            |
| Reusing or omitting salt `S`                            | Rainbow-table / cross-account precomputation                                                                      | Generate a unique >= 128-bit CSPRNG salt per password and store `(N, r, p, salt, dk)` together                                               |
| Cache-timing side channels on `V[j]`                    | Data-dependent index `j = Integerify(X) mod N` leaks memory access patterns on shared-hardware multi-tenant hosts | Prefer Argon2id (`RFC 9106`) for new greenfield password hashing when side-channel isolation matters, or isolate scrypt verification workers |
| Integer overflow in `128 * N * r`                       | Truncated heap allocation leading to UB or panics                                                                 | Use checked arithmetic (`checked_mul`) on 64-bit sizes when computing buffer lengths                                                         |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7914: The scrypt Password-Based Key Derivation Function](https://www.rfc-editor.org/info/rfc7914/)
  | Hazard | Impact | Guardrail |
  | --- | --- | --- |
  | Unbounded user-supplied `N`/`r`/`p` during verification | Denial-of-service OOM (`128 * N * r` allocation) or CPU exhaustion | Enforce strict upper bounds on `N`, `r`, `p` and total `128 * N * r * p` memory before allocating |
  | Reusing or omitting salt `S` | Rainbow-table / cross-account precomputation | Generate a unique >= 128-bit CSPRNG salt per password and store `(N, r, p, salt, dk)` together |
  | Cache-timing side channels on `V[j]` | Data-dependent index `j = Integerify(X) mod N` leaks memory access patterns on shared-hardware multi-tenant hosts | Prefer Argon2id (`RFC 9106`) for new greenfield password hashing when side-channel isolation matters, or isolate scrypt verification workers |
  | Integer overflow in `128 * N * r` | Truncated heap allocation leading to UB or panics | Use checked arithmetic (`checked_mul`) on 64-bit sizes when computing buffer lengths |
