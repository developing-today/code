# Track E Supplement (E52-E54): WebAuthn / FIDO2 Passkeys & Attestation in Rust

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Security, Auth, Cryptography & Trust) -- `E52`, `E53`, `E54`
- **Created**: 2026-12-12T03:28:00Z

## 1. Scope & Motivation

Password-based logins and SMS/TOTP codes remain vulnerable to credential stuffing and
real-time adversary-in-the-middle phishing. WebAuthn (a W3C Recommendation developed
with the FIDO Alliance since 2018) replaces shared credentials with asymmetric
public-key cryptography: the private key never leaves the user's authenticator, and
every assertion is cryptographically bound to the relying party's origin (`rp_origin`)
and a fresh server-generated challenge.

## 2. Rust WebAuthn / Passkey Crate Ecosystem (`E52`)

| Crate                        | Role                                  | Core API / Modules                                                                                                                                                                | Standards Coverage                                                                                                |
| ---------------------------- | ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| **`webauthn-rs`**            | Server-side Relying Party (RP)        | `WebauthnBuilder::new(rp_id, &rp_origin).build()`, `start_passkey_registration` / `finish_passkey_registration`, `start_passkey_authentication` / `finish_passkey_authentication` | WebAuthn passkeys combining inbuilt user verification (PIN/biometrics) with hardware cryptographic authenticators |
| **`passkey`** (`passkey-rs`) | Client & Authenticator implementation | `passkey-client`, `passkey-authenticator`, `passkey-transports`, `passkey-types`, `public-suffix`                                                                                 | WebAuthn Level 3 and CTAP2 client/authenticator flows                                                             |

Primary references:

- `webauthn-rs` crate documentation: https://docs.rs/webauthn-rs/latest/webauthn_rs/
- `passkey` (`passkey-rs`) crate documentation: https://docs.rs/passkey/latest/passkey/
- What is WebAuthn (W3C / FIDO Alliance overview): https://www.passkeys.com/what-is-webauthn

## 3. Registration, Authentication & Origin-Binding Guarantees (`E53`)

- **Registration Ceremony**: The RP constructs a `Webauthn` instance pinned to its
  canonical `rp_id` (effective domain) and `rp_origin` (full HTTPS origin), calls
  `start_passkey_registration` to emit a cryptographic challenge and persist ephemeral
  registration state server-side, then verifies the client's signed response in
  `finish_passkey_registration` before storing the returned `Passkey` public key record.
- **Authentication Ceremony**: On login, `start_passkey_authentication` issues a fresh
  challenge and short-lived authentication state; the authenticator verifies the user
  (biometrics/PIN) and signs the challenge + origin hash; `finish_passkey_authentication`
  validates the signature and updates credential metadata (such as sign counter).
- **Phishing Resistance**: Because the browser/client hashes the actual page origin into
  `clientDataJSON`, a lookalike domain cannot replay or proxy a valid assertion for the
  legitimate `rp_id`.

## 4. Integration Guidelines for ID (`E54`)

1. **Use `webauthn-rs` Passkey API by Default**: Prefer the high-level passkey
   ceremony (`start_passkey_*` / `finish_passkey_*`) over lower-level attestation-only
   modes for consumer and team logins so synced platform passkeys and roaming hardware
   keys work seamlessly.
2. **Enforce Single-Use Expiring Challenge State**: Store registration and
   authentication state in a short-TTL server store (e.g., 2-5 minutes) and consume it
   atomically on `finish_*` to prevent replay attacks.
3. **Require Multi-Credential Recovery**: Allow users to register at least two passkeys
   (e.g., platform passkey + backup hardware key) and support explicit credential
   revocation per device.
   | Crate | Role | Core API / Modules | Standards Coverage |
   | --- | --- | --- | --- |
   | **`webauthn-rs`** | Server-side Relying Party (RP) | `WebauthnBuilder::new(rp_id, &rp_origin).build()`, `start_passkey_registration` / `finish_passkey_registration`, `start_passkey_authentication` / `finish_passkey_authentication` | WebAuthn passkeys combining inbuilt user verification (PIN/biometrics) with hardware cryptographic authenticators |
   | **`passkey`** (`passkey-rs`) | Client & Authenticator implementation | `passkey-client`, `passkey-authenticator`, `passkey-transports`, `passkey-types`, `public-suffix` | WebAuthn Level 3 and CTAP2 client/authenticator flows |
