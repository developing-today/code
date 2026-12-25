# Research Supplement: RFC 9605 -- Secure Frame (SFrame) (B505-B507)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b381` / `B505-B507` (Track B)
- **Primary Sources**:
  - E. Omara, J. Uberti, S. G. Murillo, R. Barnes, and Y. Fablet, _Secure Frame (SFrame): Lightweight Authenticated Encryption for Real-Time Media_, RFC 9605 (Proposed Standard, August 2024; updated by RFC 10079): https://www.rfc-editor.org/info/rfc9605/
  - R. Barnes et al., _Updates to the SFrame Cipher Suites Registry_, RFC 10079 (November 2026): https://www.rfc-editor.org/info/rfc10079/

## 1. Compact Header Layout and Key/Nonce Derivation

SFrame provides transport- and codec-agnostic end-to-end authenticated encryption for real-time media frames passing through Selective Forwarding Units (SFUs). Its variable-length header starts with a 1-byte config byte `[X (1b) | K (3b) | Y (1b) | C (3b)]`:

- **Key ID (`KID`)**: When `X=0`, `K` directly encodes a 3-bit `KID` (`0..7`). When `X=1`, `K` encodes `(KID byte length - 1)`, supporting 1-to-8-byte big-endian unsigned integer `KID` values.
- **Counter (`CTR`)**: When `Y=0`, `C` directly encodes a 3-bit `CTR` (`0..7`). When `Y=1`, `C` encodes `(CTR byte length - 1)`, supporting 1-to-8-byte big-endian unsigned integer `CTR` values.
- **HKDF & AEAD Encryption**: Key material (`sframe_key` and `sframe_salt`) is derived via HKDF using the 8-byte big-endian `KID` and 2-byte big-endian `cipher_suite`. The AEAD nonce is formed by XORing `sframe_salt` with the current `CTR` encoded as a big-endian integer of length `AEAD.Nn`.

## 2. Security Properties and Operational Boundaries

- **Strict `(KID, CTR)` Uniqueness**: Applications MUST guarantee each `(KID, CTR)` pair is used for at most one encryption operation; senders MUST reject duplicate `(KID, CTR)` requests to avoid catastrophic AEAD nonce reuse.
- **Integrity-Only Header**: The SFrame header is authenticated (as AAD) but **not** encrypted; hop-by-hop transport encryption (such as SRTP) is relied upon to conceal `KID` and `CTR` metadata from passive network observers.
- **Symmetric Group Semantics**: Because SFrame uses symmetric AEAD keys shared among receivers, it does not provide cryptographic per-sender authentication. Clients SHOULD rotate keys (via an external E2E key-management system such as MLS) whenever participants join or leave to maintain forward secrecy and post-compromise security.

## 3. Architecture and Verification Notes

- Test all four header encoding forms (`(X,Y) in {(0,0),(0,1),(1,0),(1,1)}`) and verify that key derivation always uses the canonical 8-byte big-endian `KID`, never the compact wire bytes.
- Pair SFrame with monotonic per-sender counters and explicit key-generation/ratchet `KID` partitioning so multi-stream media senders never collide on `(KID, CTR)`.
  - E. Omara, J. Uberti, S. G. Murillo, R. Barnes, and Y. Fablet, _Secure Frame (SFrame): Lightweight Authenticated Encryption for Real-Time Media_, RFC 9605 (Proposed Standard, August 2024; updated by RFC 10079): https://www.rfc-editor.org/info/rfc9605/
  - R. Barnes et al., _Updates to the SFrame Cipher Suites Registry_, RFC 10079 (November 2026): https://www.rfc-editor.org/info/rfc10079/
