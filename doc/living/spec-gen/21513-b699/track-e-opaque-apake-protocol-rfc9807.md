# RFC 9807: The OPAQUE Augmented PAKE (aPAKE) Protocol (E925-E927)

- **Primary Source**: [RFC 9807 -- The OPAQUE Augmented Password-Authenticated Key Exchange (aPAKE) Protocol](https://www.rfc-editor.org/info/rfc9807/) (D. Bourdrez, H. Krawczyk, K. Lewi, C. A. Wood; IRTF CFRG; July 2025; Informational; DOI `https://doi.org/10.17487/RFC9807`)
- **Batch / Track**: `21513-b699` / Track E (`E925-E927`)
- **Related Issues**: Refs #21513, Refs #18437, Refs #20785

## 1. Protocol Architecture and Cryptographic Dependencies

OPAQUE is an Augmented (Asymmetric) PAKE protocol composing three primitives:

1. **Prime-order OPRF** (`modeOPRF = 0x00`, RFC 9497): `Blind`, `BlindEvaluate`, `Finalize`, `DeriveKeyPair`.
2. **Envelope Key Recovery**: Derives client AKE keypair deterministically from `randomized_password = Extract("", concat(oprf_output, Stretch(oprf_output)))` using a random-key robust MAC (e.g., HMAC; never GMAC).
3. **3-Message AKE (OPAQUE-3DH)**: Provides mutual authentication, Key Compromise Impersonation (KCI) resistance, and active forward secrecy without disclosing the password to the server (even during registration).

All nonces and seeds default to `Nn = Nseed = 32` bytes. Wire structs use TLS 1.3 presentation syntax (RFC 8446 Section 3).

## 2. Two-Stage Protocol Flows

### 2.1 Registration (Requires Server-Authenticated Confidential Channel)

1. Client -> Server: `RegistrationRequest { blinded_message[Noe] }`
2. Server -> Client: `RegistrationResponse { evaluated_message[Noe], server_public_key[Npk] }` (OPRF key derived via `Expand(oprf_seed, concat(credential_identifier, "OprfKey"), Nok)` and `DeriveKeyPair(seed, "OPAQUE-DeriveKeyPair")`)
3. Client -> Server: `RegistrationRecord { client_public_key[Npk], masking_key[Nh], Envelope { envelope_nonce[Nn], auth_tag[Nm] } }`
4. Client outputs `export_key` (never known to server); server persists `RegistrationRecord` indexed by unique `credential_identifier`.

### 2.2 Online Authenticated Key Exchange (KE1 / KE2 / KE3)

1. **KE1 (Client -> Server)**: `CredentialRequest { blinded_message[Noe] }` + `AuthRequest { client_nonce[Nn], client_public_keyshare[Npk] }`
2. **KE2 (Server -> Client)**: `CredentialResponse { evaluated_message[Noe], masking_nonce[Nn], masked_response[Npk + Nn + Nm] }` + `AuthResponse { server_nonce[Nn], server_public_keyshare[Npk], server_mac[Nm] }`
   - Masks `concat(server_public_key, record.envelope)` with `Expand(masking_key, concat(masking_nonce, "CredentialResponsePad"), Npk + Nn + Nm)`.
   - Unregistered clients receive a simulated fake `CredentialResponse` (random `client_public_key`, random `masking_key`, all-zero `envelope`) to prevent client enumeration.
3. **KE3 (Client -> Server)**: `KE3 { client_mac[Nm] }`
   - Client verifies `envelope.auth_tag` (`EnvelopeRecoveryError` wipes all intermediates) and `server_mac` (`ServerAuthenticationError`) before emitting `KE3` or using `export_key`.
   - Server `ServerFinish(ke3)` MUST verify `ct_equal(ke3.client_mac, expected_client_mac)` (`ClientAuthenticationError`) before returning `session_key`.

## 3. OPAQUE-3DH Key Schedule

- **Preamble**: `concat("OPAQUEv1-", I2OSP(len(context), 2), context, I2OSP(len(client_identity), 2), client_identity, ke1, I2OSP(len(server_identity), 2), server_identity, credential_response, server_nonce, server_public_keyshare)` (identities default to respective public keys when omitted).
- **3DH Shared Secret**: `ikm = concat(dh1, dh2, dh3)` combining ephemeral-ephemeral, client-ephemeral/server-static, and client-static/server-ephemeral DH outputs.
- **TLS 1.3-Style Labels** (`"OPAQUE-" + Label`):
  - `handshake_secret = Derive-Secret(prk, "HandshakeSecret", Hash(preamble))`
  - `session_key = Derive-Secret(prk, "SessionKey", Hash(preamble))`
  - `Km2 = Derive-Secret(handshake_secret, "ServerMAC", "")`
  - `Km3 = Derive-Secret(handshake_secret, "ClientMAC", "")`

## 4. Recommended 128-Bit Configurations (Section 7)

| Profile                 | OPRF / Group                           | KDF / MAC / Hash                            | Key Stretching Function (KSF)                           |
| ----------------------- | -------------------------------------- | ------------------------------------------- | ------------------------------------------------------- |
| Ristretto255 + Argon2id | `ristretto255-SHA512` / `ristretto255` | `HKDF-SHA-512` / `HMAC-SHA-512` / `SHA-512` | `Argon2id(S=0^16, p=4, T=Nh, m=2^21, t=1, v=0x13, y=2)` |
| P-256 + Argon2id        | `P256-SHA256` / `P-256`                | `HKDF-SHA-256` / `HMAC-SHA-256` / `SHA-256` | `Argon2id(S=0^16, p=4, T=Nh, m=2^21, t=1, v=0x13, y=2)` |
| P-256 + scrypt          | `P256-SHA256` / `P-256`                | `HKDF-SHA-256` / `HMAC-SHA-256` / `SHA-256` | `scrypt(S=0^16, N=32768, r=8, p=1, dkLen=32)`           |

## 5. Security Safeguards and Test Vectors

- **Key Validation**: Both sides MUST validate peer public keys (for P-256/P-384/P-521 per NIST SP 800-56Ar3 Section 5.6.2.3.4; reject point at infinity for keys and DH shared secrets).
- **Random-Key Robust MAC**: MUST use a key-robust MAC (such as HMAC) for `Envelope.auth_tag` to block partitioning oracle attacks.
- **Constant-Time & Zeroization**: Use `ct_equal` for all MAC/tag checks, delete all intermediate secrets on `EnvelopeRecoveryError`, and never expose `export_key` before server authentication completes.
- **Appendix C Vectors**: Includes 6 Real Test Vectors (ristretto255, Curve25519, P-256 with and without explicit identities) and 3 Fake Test Vectors (unregistered client enumeration defense) using `KSF = Identity`. No IANA actions.

## 6. Verification Checklist (Producer Static Audit)

- Confirm `Recover` zeroes all intermediary secrets on `EnvelopeRecoveryError`.
- Confirm `ServerFinish` refuses to output `session_key` on `ClientAuthenticationError`.
- Confirm `Envelope.auth_tag` uses a random-key robust MAC (HMAC) and `ct_equal` comparison.
- Cross-check all 6 real and 3 fake Appendix C test vectors against wire structs (`KE1`, `KE2`, `KE3`, `export_key`, `session_key`).
