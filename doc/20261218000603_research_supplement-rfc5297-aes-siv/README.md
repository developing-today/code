# RFC 5297: Synthetic Initialization Vector (SIV) Authenticated Encryption Using AES

- **Batch**: `21513-b322` (`code-producer-seat`)
- **Track / Cells**: Track B (`B427`-`B429`)
- **Primary Source**: https://www.rfc-editor.org/info/rfc5297/ (D. Harkins, Informational, October 2008)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Design Goal: Deterministic & Nonce-Misuse Resistant AEAD

RFC 5297 specifies **SIV (Synthetic Initialization Vector)** authenticated encryption using AES (based on Rogaway & Shrimpton's DAE construction). SIV accepts a key, a plaintext, and a vector of multiple variable-length associated data (AD) octet strings.

- **Two independent subkeys**: SIV splits the total key into two equal-length AES keys: `K1` for the `S2V` (String-to-Vector) PRF/MAC stage and `K2` for AES-CTR encryption.
- **Double-width suite names**: RFC 5297 names AEAD suites by **total** key length (`K1 || K2`):
  - `AEAD_AES_SIV_CMAC_256`: 32-octet total key (two 128-bit AES keys)
  - `AEAD_AES_SIV_CMAC_384`: 48-octet total key (two 192-bit AES keys)
  - `AEAD_AES_SIV_CMAC_512`: 64-octet total key (two 256-bit AES keys; `P_MAX = 2^132` octets, `C_MAX = 2^132 + 16` octets)

## 2. S2V and SIV-CTR Construction

1. **S2V (Section 2.4)**: Bootstraps with `AES-CMAC(K1, 0^128)`, then iteratively applies finite-field doubling (`dbl` over `x^128 + x^7 + x^2 + x + 1`) and XOR with `AES-CMAC(K1, S_i)` across each associated data component `S1..S_{n-1}`. The final component (plaintext `S_n`) is XORed with the running state (or padded with `10*` if `< 128` bits) and passed to a final `AES-CMAC` to produce the 16-byte synthetic IV / authentication tag `V`.
2. **Encryption (SIV-CTR)**: Masks two bits of `V` to derive counter `Q`, encrypts plaintext with `AES-CTR(K2, Q)`, and outputs `V || C`.
3. **Decryption**: Splits `V` and `C`, derives `Q`, decrypts `C` to candidate plaintext `P'`, recomputes `V' = S2V(K1, AD..., P')`, and returns `P'` **only** if `V' == V` (otherwise returns an error and releases no plaintext).

## 3. Nonce-Misuse Resistance & Component Limits

- **Deterministic vs. Nonce-based**: In deterministic mode, no nonce is passed. In nonce-based mode, the nonce (recommended >= 128 bits if random) is passed as the final associated-data string immediately before the plaintext.
- **Nonce reuse impact**: Because `V` depends on all AD strings and the entire plaintext, reusing a nonce with two _different_ messages produces completely different synthetic IVs and keystreams -- authenticity is unaffected and an attacker learns only whether two messages (with identical AD) were identical.
- **AD component bound**: Because AES has a 128-bit block size, `S2V` MUST NOT receive more than **127** total input components. Since the plaintext occupies one component, callers may pass at most **126** associated-data components.

## 4. Verification Checklist (Static Audit)

- Confirm total key sizing (`AEAD_AES_SIV_CMAC_256` = two 128-bit keys, `512` = two 256-bit keys) and split into `K1` (S2V/AES-CMAC) and `K2` (AES-CTR).
- Confirm nonce-misuse resistance (identical-message detection only; authenticity preserved) and distinction from `AES-GCM-SIV` (RFC 8452, polynomial hash).
- Confirm maximum of 127 `S2V` components (at most 126 associated-data strings plus plaintext).
