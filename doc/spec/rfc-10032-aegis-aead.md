# RFC 10032: The AEGIS Authenticated Encryption Algorithms

## Metadata

- **RFC:** [RFC 10032](https://www.rfc-editor.org/info/rfc10032/)
- **Title:** The AEGIS Authenticated Encryption Algorithms
- **Status:** Informational (IRTF Stream, CFRG Consensus)
- **Published:** September 2026
- **DOI:** `10.17487/RFC10032`
- **Authors:** F. Denis (Fastly), S. Lucas
- **Normative References:** NIST FIPS 197 (AES), RFC 5116 (AEAD Interface), RFC 5869 (HKDF), RFC 6234 (SHA-2)

## 1. Architecture and Design Properties

RFC 10032 specifies the AEGIS family of inverse-free Authenticated Encryption with Associated Data (AEAD) algorithms based on the AES round function `AESRound(in, rk)` (following AEGIS v1.1), along with parallel SIMD/VAES variants, a stream cipher mode, and dedicated MAC modes.

- **Inverse-Free Construction:** Uses only the forward AES round function (no AES decryption round), optimizing hardware AES-NI / ARMv8 Crypto / VAES throughput.
- **Cold-Boot Mitigation:** The secret key is consumed solely during `Init` and can be zeroized immediately afterward.
- **Forward State Security:** Compromise of the internal state does not recover the secret key or prior internal states.

## 2. Algorithm Family, Parameters, and IANA Registrations (Sections 3 - 5, 10)

| Algorithm                         | IANA AEAD ID | Key     | Nonce   | State                  | Block Rate | Tag Sizes      | Parallelism (`D`) |
| :-------------------------------- | :----------- | :------ | :------ | :--------------------- | :--------- | :------------- | :---------------- |
| `AEGIS-128L` (`AEAD_AEGIS128L`)   | `32`         | 128-bit | 128-bit | 1024-bit (`S0..S7`)    | 256-bit    | 128 or 256-bit | `D = 1`           |
| `AEGIS-256` (`AEAD_AEGIS256`)     | `33`         | 256-bit | 256-bit | 768-bit (`S0..S5`)     | 128-bit    | 128 or 256-bit | `D = 1`           |
| `AEGIS-128X2` (`AEAD_AEGIS128X2`) | `34`         | 128-bit | 128-bit | 2048-bit (256-bit reg) | 512-bit    | 128 or 256-bit | `D = 2`           |
| `AEGIS-128X4` (`AEAD_AEGIS128X4`) | `35`         | 128-bit | 128-bit | 4096-bit (512-bit reg) | 1024-bit   | 128 or 256-bit | `D = 4`           |
| `AEGIS-256X2` (`AEAD_AEGIS256X2`) | `36`         | 256-bit | 256-bit | 1536-bit (256-bit reg) | 256-bit    | 128 or 256-bit | `D = 2`           |
| `AEGIS-256X4` (`AEAD_AEGIS256X4`) | `37`         | 256-bit | 256-bit | 3072-bit (512-bit reg) | 512-bit    | 128 or 256-bit | `D = 4`           |

- **Length Limits:** `P_MAX = A_MAX = 2^61 - 1` bytes.
- **Defaults:** `AEGIS-128L` and `AEGIS-256` SHOULD remain the default choices; parallel `X2`/`X4` modes SHOULD only be used when mutually negotiated by peers.
- **Parallel Domain Separation:** For `D` parallel lanes (`i in 0..D-1`), each lane mixes a 128-bit context block `ctx[i] = ZeroPad(Byte(i) || Byte(D - 1), 128)` XORed into `V[3,i]`/`V[7,i]` (128X) or `V[3,i]`/`V[5,i]` (256X) during `Init`. Setting `D = 1` produces the exact base algorithm (`AEGIS-128L` or `AEGIS-256`).

## 3. Core Constants, Schedule, and Modes (Sections 3 - 8)

- **Fibonacci Constants:**
  - `C0 = 0x000101020305080d1522375990e97962`
  - `C1 = 0xdb3d18556dc22ff12011314273b528dd`
- **Initialization Rounds:** `10` state updates for `AEGIS-128L`/`128X`; `4 x 4 = 16` state updates for `AEGIS-256`/`256X`.
- **Finalization Rounds:** `7` state updates absorbing `LE64(|ad|) || LE64(|msg|)` (bit lengths in little-endian 64-bit integers).
- **Combined Wire Encoding:** `ciphertext || tag`.
- **Stream Cipher Mode (`Stream(len, key, nonce)`):** Encrypts `Zeros(len)` with empty associated data and omits `Finalize`.
- **MAC Modes (`AEGISMAC-128L`, `AEGISMAC-256`, `AEGISMAC-128X`, `AEGISMAC-256X`):**
  - This is the **only** AEGIS mode that allows `(key, nonce)` reuse across different inputs.
  - MUST NOT be used as a general-purpose cryptographic hash function or KDF.

## 4. Security Requirements and Bounds (Section 9)

- **Nonce Uniqueness:** A `(key, nonce)` pair MUST NOT be reused for encryption, even if the tag length or associated data differs.
  - `AEGIS-128L` / `128X`: Random 128-bit nonces are safe up to `2^48` messages (~`2^-33` collision probability).
  - `AEGIS-256` / `256X`: Random 256-bit nonces have no practical message limit and provide 256-bit plaintext and state-recovery security.
- **Constant-Time Verification and Release:** Decryption MUST verify the authentication tag in constant time (`CtEq`) and MUST zeroize and never release unverified plaintext upon authentication failure.
- **Key Commitment:** Receiver-binding key commitment is approximately `2^64` for 128-bit tags and `2^128` for 256-bit tags. When an adversary can control associated data (`ad`), applications requiring strong commitment SHOULD either hash `ad` with a >=128-bit collision-resistant hash (e.g., SHA-256) or derive the key via HKDF with `ad` bound in `info` (never in `salt`).
- **Quantum and Forgery Resistance:** Resilient under the Q1 quantum attack model; 256-bit tags provide `>128-bit` differential forgery security.

## 5. Implementation Checklist

- [ ] Implement `AESRound` using hardware acceleration where available; zeroize raw key material immediately after `Init`.
- [ ] Enforce strict `(key, nonce)` uniqueness for all encryption modes and constant-time `CtEq` tag verification with zeroization on error.
- [ ] Map IANA AEAD IDs `32..37` cleanly; default to `AEGIS-128L` (`32`) and `AEGIS-256` (`33`).
- [ ] Restrict `(key, nonce)` reuse strictly to `AEGISMAC-*` and enforce non-hash / non-KDF usage boundaries.
