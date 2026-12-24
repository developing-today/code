# IETF RFC 6904: Encryption of Header Extensions in SRTP

- **Primary Source**: [IETF RFC 6904](https://www.rfc-editor.org/info/rfc6904/) -- _Encryption of Header Extensions in the Secure Real-time Transport Protocol (SRTP)_, J. Lennox (April 2013, Proposed Standard; updates RFC 3711); see also [IETF RFC 9335](https://www.rfc-editor.org/info/rfc9335/) (_Cryptex_) for deployment comparison
- **Batch / Track**: `21513-b622` / Track C (`C823-C825`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Motivation

In base SRTP (RFC 3711), RTP header extensions (RFC 5285 / RFC 8285) are authenticated but transmitted in the clear. However, certain header extensions -- notably per-packet client-to-mixer and mixer-to-client audio level indications (RFC 6464, RFC 6465) -- leak sensitive conversational metadata (such as who is speaking and speech cadence) to eavesdroppers. RFC 6904 updates RFC 3711 to provide **selective encryption** of individual RTP header extensions and requires all future SRTP encryption transforms to define how header extensions are encrypted.

## 2. Core Mechanism and Constraints

1. **Keystream-Only Masking Architecture**:
   - RFC 6904 applies **only** to encryption transforms that produce a pseudorandom keystream XORed with plaintext (such as AES-CM / CTR or f8); it cannot be used with non-keystream modes like ECB or CBC.
   - A dedicated header-extension encryption keystream is derived via SRTP key derivation and masked selectively onto only the element payloads of extensions marked for encryption, leaving extension IDs, lengths, padding, and unencrypted extensions readable to RTP middleboxes.
2. **SDP Signaling and Backward Compatibility**:
   - Endpoints signal encrypted header extensions in SDP by negotiating encrypted extension URIs alongside (or in place of) cleartext extension URIs.
   - Appendix A supplies normative key derivation and AES-CM header encryption test vectors for interoperability testing.

## 3. Operational Trade-Offs and Modern Context (RFC 9335 Cryptex)

- **Selective Middlebox Visibility**: RFC 6904 remains relevant when specific header extensions must stay in the clear for RTP middleboxes while encrypting sensitive extensions such as audio levels.
- **Identifier Space Bloat**: As later analyzed in RFC 9335 (Cryptex), offering both cleartext and encrypted forms of each extension can exceed the 14-ID limit of RFC 8285 one-byte header extensions and force two-byte headers with extra per-packet wire overhead; when middleboxes do not need cleartext extensions, RFC 9335 Cryptex offers simpler all-or-nothing encryption of CSRCs and header extensions.
