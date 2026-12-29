# Research Supplement: Passkeys, WebAuthn PRF Key Derivation, and Threshold Recovery (Track E: E25-E27)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track E (E25 WebAuthn and FIDO2 passkey credentials, E26 WebAuthn PRF extension for end-to-end encryption keys, E27 SLIP-0039 Shamir threshold mnemonic recovery)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

End-to-end encrypted local-first applications struggle with password fatigue and catastrophic key loss. This supplement evaluates modern hardware-backed authentication and threshold recovery primitives for ID:

1. How do WebAuthn / FIDO2 passkeys eliminate phishing and shared-secret password databases across web and native clients?
2. How does the WebAuthn PRF (Pseudo-Random Function) extension let a passkey derive deterministic symmetric encryption keys client-side without exposing private key material?
3. How does SLIP-0039 structure Shamir secret sharing into human-transcribable threshold recovery shares?

## 2. Primary Source Findings

### 2.1 WebAuthn and FIDO2 Passkeys (E25)

WebAuthn Level 3 standardizes public-key credential creation and assertion bound cryptographically to a Relying Party ID (origin), making credential phishing across lookalike domains impossible (see [W3C WebAuthn Level 3](https://www.w3.org/TR/webauthn-3/), [FIDO Alliance Passkeys](https://fidoalliance.org/passkeys/), and [MDN Web Authentication API](https://developer.mozilla.org/en-US/docs/Web/API/Web_Authentication_API)).

- **Discoverable (resident) credentials**: Modern passkeys store user-handle metadata on the authenticator (or synced platform keychain), enabling username-less biometric sign-in.
- **Synced vs. device-bound trade-offs**: Platform-synced passkeys (iCloud Keychain, Google Password Manager) reduce lockout risk across devices, whereas hardware security keys provide strict non-exportable custody (see [passkeys.dev](https://passkeys.dev/)).

### 2.2 WebAuthn PRF Extension for Client-Side Key Derivation (E26)

Standard WebAuthn assertions only prove authentication via a signature; they do not produce a symmetric key for decrypting local-first data. The WebAuthn `prf` extension (backed by CTAP2 `hmac-secret`) evaluates a keyed PRF on the authenticator using an application-supplied salt and returns a deterministic 32-byte secret to the client (see [W3C WebAuthn Level 3](https://www.w3.org/TR/webauthn-3/)).

- **Key-wrapping pattern**: Clients pass the PRF output through HKDF to derive a Key Encryption Key (KEK) that unwraps the workspace's random Data Encryption Key (DEK). Wrapping a separate DEK lets users add multiple passkeys or rotate recovery keys without re-encrypting the entire workspace.
- **Fallback planning**: Because not every legacy authenticator or browser environment supports `prf`, applications pair PRF wrapping with an explicit passphrase or recovery-key slot wrapping the same DEK.

### 2.3 SLIP-0039 Threshold Recovery Shares (E27)

Single recovery codes create a single point of failure (lost or stolen). SLIP-0039 specifies a two-level Shamir Secret Sharing scheme encoded as checksummed 20- or 33-word mnemonics from a 1024-word list designed for minimal visual/phonetic ambiguity (see [SLIP-0039 Specification](https://github.com/satoshilabs/slips/blob/master/slip-0039.md)).

- **Group and member thresholds**: Supports flexible policies such as 2-of-3 personal shares or 2-of-2 groups (for example, 1 personal backup + 2-of-3 trusted contacts).
- **Reed-Solomon checksums**: Built-in error detection catches transcription typos immediately during recovery.

## 3. Comparative Summary

| Primitive               | Primary Function                 | Phishing Resistance  | Offline Local Unlock              | Key Operational Caveat                    |
| ----------------------- | -------------------------------- | -------------------- | --------------------------------- | ----------------------------------------- |
| WebAuthn Passkeys       | Origin-bound authentication      | High (RP ID bound)   | Platform-dependent                | Signature-only without PRF extension      |
| WebAuthn PRF + DEK Wrap | Client-side symmetric key unwrap | High                 | Yes (cached salt + authenticator) | Partial support on older authenticators   |
| SLIP-0039 Shares        | M-of-N threshold key recovery    | N/A (offline backup) | Yes                               | Requires educating users on share storage |

## 4. Design Takeaways for ID

1. **Always wrap a random workspace DEK rather than encrypting data directly with a passkey PRF output**: Multi-slot DEK wrapping lets one workspace be unlocked by a synced passkey, a hardware YubiKey, or a recovery key seamlessly.
2. **Use WebAuthn PRF as the primary passwordless unlock path where supported**: Deriving the KEK via PRF + HKDF removes master-password prompts on modern browsers and OS keychains.
3. **Offer optional M-of-N SLIP-0039 recovery shares for high-value workspaces**: Threshold shares avoid both single-sheet loss and single-custodian theft.

## 5. References

1. [W3C WebAuthn Level 3](https://www.w3.org/TR/webauthn-3/)
2. [FIDO Alliance Passkeys](https://fidoalliance.org/passkeys/)
3. [MDN Web Authentication API](https://developer.mozilla.org/en-US/docs/Web/API/Web_Authentication_API)
4. [passkeys.dev](https://passkeys.dev/)
5. [SLIP-0039 Specification](https://github.com/satoshilabs/slips/blob/master/slip-0039.md)
   | Primitive | Primary Function | Phishing Resistance | Offline Local Unlock | Key Operational Caveat |
   | --- | --- | --- | --- | --- |
   | WebAuthn Passkeys | Origin-bound authentication | High (RP ID bound) | Platform-dependent | Signature-only without PRF extension |
   | WebAuthn PRF + DEK Wrap | Client-side symmetric key unwrap | High | Yes (cached salt + authenticator) | Partial support on older authenticators |
   | SLIP-0039 Shares | M-of-N threshold key recovery | N/A (offline backup) | Yes | Requires educating users on share storage |
