# Research Supplement: RFC 8308 -- Extension Negotiation in SSH

- **Batch**: `21513-b365` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B484`-`B486`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: D. Bider, _Extension Negotiation in the Secure Shell (SSH) Protocol_, RFC 8308 (March 2018; updates RFCs 4251, 4252, 4253, 4254) -- https://www.rfc-editor.org/info/rfc8308/

## 1. Signaling Indicators in `SSH_MSG_KEXINIT` and `SSH_MSG_EXT_INFO` (B484)

RFC 8308 introduces a backward-compatible extension negotiation mechanism so SSH peers can advertise capabilities (such as accepted public-key signature algorithms) without trial-and-error auth penalties:

- **Role-Specific Indicator Names in `kex_algorithms` (First KEX Only)**:
  - Client adds `"ext-info-c"` to `kex_algorithms` in its initial `SSH_MSG_KEXINIT`.
  - Server adds `"ext-info-s"` to `kex_algorithms` in its initial `SSH_MSG_KEXINIT`.
  - Peers MUST NOT send the opposite role's indicator name, and if `"ext-info-c"` or `"ext-info-s"` is ever negotiated as an actual key exchange method, both parties **MUST disconnect**.
- **`SSH_MSG_EXT_INFO` (Message Number `7`)**:
  - Sent immediately after the first `SSH_MSG_NEWKEYS` (only if the counterparty advertised its indicator), carrying `uint32 nr-extensions` followed by `(string extension-name, string extension-value)` pairs.
  - The relative order of extensions in `SSH_MSG_EXT_INFO` MUST be ignored, and unknown extension names MUST be ignored.

## 2. Initially Defined Extensions and Compatibility Guardrails (B485)

RFC 8308 Section 3 defines four initial extensions:

1. **`server-sig-algs`**: Sent by the server as a comma-separated `name-list` of public-key signature algorithms accepted for client `publickey` userauth (essential for negotiating RFC 8332 `rsa-sha2-256` / `rsa-sha2-512` before sending `SSH_MSG_USERAUTH_REQUEST`).
2. **`delay-compression`**: Allows deferring compression activation until after authentication succeeds (mitigating pre-auth compression side channels). Note: uses binary `extension-value` encoding; OpenSSH clients `<= 7.5` erroneously disconnected on null bytes inside `SSH_MSG_EXT_INFO` (fixed in OpenSSH 7.6).
3. **`no-flow-control`**: Signals preference to disable SSH channel window flow control (`"p"` preferred, `"s"` supported).
4. **`elevation`**: Allows clients to request or suppress Windows UAC elevation semantics (`"y"`, `"n"`, `"d"`).

## 3. Spec-Gen Invariants and Test Targets (B486)

- **SSH Extension Negotiation Test Targets**:
  1. Verify a server sends `SSH_MSG_EXT_INFO` after its first `SSH_MSG_NEWKEYS` ONLY when the client included `"ext-info-c"` in its first `SSH_MSG_KEXINIT`.
  2. Verify negotiating `"ext-info-c"` or `"ext-info-s"` as the selected KEX algorithm triggers an immediate disconnect.
  3. Verify a peer ignores unrecognized extension names and treats `SSH_MSG_EXT_INFO` extension entries as order-independent.
  4. Verify a client receiving `server-sig-algs` containing `rsa-sha2-256` selects `rsa-sha2-256` on its first `publickey` auth attempt without probing legacy `ssh-rsa`.
- **Primary Source**: D. Bider, _Extension Negotiation in the Secure Shell (SSH) Protocol_, RFC 8308 (March 2018; updates RFCs 4251, 4252, 4253, 4254) -- https://www.rfc-editor.org/info/rfc8308/
