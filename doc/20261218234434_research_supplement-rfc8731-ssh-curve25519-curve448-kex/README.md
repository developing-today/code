# Research Supplement: RFC 8731 -- SSH Key Exchange Using Curve25519 and Curve448

- **Batch**: `21513-b369` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B490`-`B492`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: A. Adamantiadis, S. Josefsson, and M. D. Baushke, _Secure Shell (SSH) Key Exchange Method Using Curve25519 and Curve448_, RFC 8731 (February 2020) -- https://www.rfc-editor.org/info/rfc8731/

## 1. Registered KEX Methods and Protocol Message Reuse (B490)

RFC 8731 standardizes two Elliptic Curve Diffie-Hellman key exchange methods in the IANA SSH Key Exchange Method Names registry, reusing the `SSH_MSG_KEX_ECDH_INIT` (`30`) and `SSH_MSG_KEX_ECDH_REPLY` (`31`) message numbers from RFC 5656 Section 7.1:

- **`curve25519-sha256`**: Uses X25519 (RFC 7748, **32-byte** ephemeral public keys and shared secret) with **SHA-256** as the exchange hash `H` (wire-equivalent to the historical `curve25519-sha256@libssh.org` vendor name).
- **`curve448-sha512`**: Uses X448 (RFC 7748, **56-byte** ephemeral public keys and shared secret) with **SHA-512** as the exchange hash `H`.
- **Wire Encoding of Public Keys**: Ephemeral public keys `Q_C` and `Q_S` are transmitted as raw SSH `string` values (`uint32` length + 32 or 56 octets, following RFC 7748 little-endian u-coordinate encoding).

## 2. Shared Secret `mpint` Conversion and All-Zero Failure Rule (B491)

Unlike RFC 5656's SEC1 point conversion, RFC 8731 defines explicit handling for the raw RFC 7748 shared secret `X`:

1. **Mandatory All-Zero Abort**: If the computed X25519/X448 shared secret `X` is **all zero-bytes** (indicative of a low-order contributory peer key), the key exchange **MUST fail** immediately.
2. **Unsigned Big-Endian `mpint` Normalization**: The 32-byte or 56-byte `X` is interpreted as an unsigned big-endian integer and encoded as an SSH `mpint` (`K`):
   - Strip leading `0x00` bytes.
   - If the most significant bit of the first non-zero byte is `1` (`>= 0x80`), prepend a single `0x00` byte so `mpint` remains positive.
   - Consequently, the encoded `mpint` length may be shorter or longer than 32 / 56 bytes.

## 3. Spec-Gen Invariants and Test Targets (B492)

- **SSH Curve25519/Curve448 KEX Test Targets**:
  1. Verify `curve25519-sha256` rejects peer public keys whose length `!= 32` bytes and `curve448-sha512` rejects peer public keys whose length `!= 56` bytes.
  2. Verify feeding a known RFC 7748 low-order point (producing an all-zero shared secret `X`) forces immediate key-exchange abort.
  3. Verify `mpint` shared-secret encoding strips leading zeros and prepends `0x00` when the high bit is set (`0x80..0xff`), matching RFC 4251 `mpint` canonical form.
  4. Verify `curve25519-sha256` and `curve25519-sha256@libssh.org` produce identical exchange hashes `H` and session keys for identical transcripts.
- **Primary Source**: A. Adamantiadis, S. Josefsson, and M. D. Baushke, *Secure Shell (SSH) Key Exchange Method Using Curve25519 and Curve448*, RFC 8731 (February 2020) -- https://www.rfc-editor.org/info/rfc8731/
