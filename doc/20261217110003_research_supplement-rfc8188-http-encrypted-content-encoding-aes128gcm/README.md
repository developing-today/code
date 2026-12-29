# RFC 8188: Encrypted Content-Encoding for HTTP (`aes128gcm`)

- **Batch**: `21513-b295` (`Track B`, cells `B391`-`B393`)
- **Primary Sources**:
  - [RFC 8188: Encrypted Content-Encoding for HTTP](https://www.rfc-editor.org/info/rfc8188/) (June 2017, M. Thomson)
  - [RFC 8291: Message Encryption for Web Push](https://www.rfc-editor.org/info/rfc8291/) (November 2017, primary consumer of `aes128gcm`)

## 1. Content Coding & Header Block Format (B391)

RFC 8188 defines the `aes128gcm` HTTP content coding for end-to-end payload encryption independent of transport TLS:

- **Fixed primitive set**: `aes128gcm` uses `AEAD_AES_128_GCM` with a 128-bit content-encryption key derived via HKDF (RFC 5869). Cipher agility is achieved by registering new content-coding tokens rather than negotiating sub-parameters, allowing standard HTTP `Accept-Encoding` negotiation.
- **In-body encryption header**: All decryption parameters except the keying material are carried in a binary header prepended to the message body: a random `salt`, a fixed record size `rs` (values smaller than `18` are invalid), an unsigned 8-bit `idlen`, and a variable-length `keyid` identifying the keying material.

## 2. Framed Records, Truncation Detection, and Streaming (B392)

- **Chunked AEAD records**: Splitting plaintext into fixed-size records enables streaming decryption and limited random access without buffering entire multi-megabyte bodies. Smaller records reduce random-access overhead, while larger records (or a single record) reduce framing overhead.
- **Truncation protection**: Distinct padding delimiters on intermediate vs. final records allow receivers to detect message truncation.
- **Keying hygiene**: Implementations SHOULD generate a fresh random `salt` per message to avoid content-encryption key reuse and MUST respect AEAD_AES_128_GCM data-encryption limits.

## 3. Security Boundaries & Web Push Usage (B393)

- **Origin authentication only**: Because `aes128gcm` uses symmetric AEAD, any party possessing the shared key can forge valid ciphertext; it provides confidentiality and symmetric integrity, not asymmetric non-repudiation.
- **Metadata & compression leaks**: HTTP header fields (such as `Content-Type`) remain unencrypted and can leak payload metadata. When used in Web Push (RFC 8291), `Content-Encoding` MUST contain exactly one `aes128gcm` value and MUST NOT be combined with compression encodings to prevent compression side-channel leaks; padding should also be distributed across records rather than concentrated at the tail.
- **Engineering takeaways for `developing-today/code`**:
  - Reject `rs < 18` during header parsing and enforce final-record delimiter checks to prevent silent truncation.
  - Avoid combining HTTP compression with `aes128gcm` when attacker-controlled input and protected data coexist in the same payload.

Refs #21513
Refs #18437
Refs #20785

## Follow-up

- [CHECKLIST.md](CHECKLIST.md) -- aes128gcm record-size/truncation validation checklist (#27239).
