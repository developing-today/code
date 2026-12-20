# RFC 4493: The AES-CMAC Algorithm (Subkeys, Padding, and Truncation)

- **Track / Cells**: Track B (`B421`-`B423`)
- **Batch**: `21513-b318` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://www.rfc-editor.org/info/rfc4493/>
- **Companion Reference**: <https://datatracker.ietf.org/doc/draft-songlee-aes-cmac/03/>

## 1. Purpose and Relation to CBC-MAC

RFC 4493 (J. Song, R. Poovendran, J. Lee, T. Iwata, June 2006) specifies **AES-CMAC**, a cipher-based Message Authentication Code built on AES-128 (OMAC1) that eliminates the length-extension vulnerabilities of raw CBC-MAC on variable-length messages:

- **Inputs**: A 128-bit AES key `K`, an arbitrary-length message `M` (including the empty message, `len = 0`), and its octet length `len`.
- **Output**: A 128-bit MAC by default, using two derived 128-bit subkeys `K1` and `K2` to domain-separate complete final blocks from padded incomplete final blocks.

## 2. Subkey Generation (`Generate_Subkey`)

Given AES-128 key `K`, `const_Zero = 0^128`, and `const_Rb = 0x00000000000000000000000000000087` (representing the irreducible polynomial `x^128 + x^7 + x^2 + x + 1` in `GF(2^128)`):

1. Compute `L = AES-128(K, const_Zero)`.
2. Derive `K1`: if `MSB(L) == 0`, set `K1 = L << 1`; otherwise set `K1 = (L << 1) XOR const_Rb`.
3. Derive `K2`: if `MSB(K1) == 0`, set `K2 = K1 << 1`; otherwise set `K2 = (K1 << 1) XOR const_Rb`.

Constant-time implementations avoid branching on `MSB(L)` or `MSB(K1)` by computing a mask from the high bit and applying bitwise AND with `const_Rb`.

## 3. Block Partitioning, Padding, and Truncation

1. **Block count**: Partition `M` into `n = ceil(len / 16)` 128-bit blocks `M_1, ..., M_n`. If `len == 0`, set `n = 1` and treat the final block as incomplete.
2. **Last-block masking**:
   - If `len > 0` and `len % 16 == 0` (complete final block): `M_last = M_n XOR K1`.
   - Otherwise (incomplete or empty message): apply `10^i` bit padding (`0x80` followed by zero octets to 16 bytes) and set `M_last = padding(M_n) XOR K2`.
3. **CBC-MAC pass**: Initialize `X = 0^128`, compute `X = AES-128(K, X XOR M_i)` for `i = 1..n-1`, then output `T = AES-128(K, X XOR M_last)`.
4. **Truncation rules**: Truncated MACs MUST take the **most significant bits first**. The truncated length MUST be agreed before communication starts and MUST NOT change during the lifetime of key `K`.

## 4. Relevance to Spec-Gen and Cryptographic Conformance

RFC 4493 conformance suites should verify:

- The four canonical test vectors (`len = 0`, `16`, `40`, `64` octets) exercising both `K1` (complete) and `K2` (padded/empty) paths.
- Constant-time `GF(2^128)` doubling for `K1`/`K2` and constant-time tag comparison during verification.
- MSB-first truncation and fixed tag-length binding per key lifetime.
