# Password KDF call-site audit (#23709)

- Issue: [#23709](https://github.com/developing-today/code/issues/23709)
- Lane: `agent-next-25-local`
- Slice: verify the password-hashing criterion against current source
- Scope: Rust password-hashing and passphrase-wrapping code in this repository

## Result

Every password-hashing site found by the source audit uses Argon2id. The HKDF-SHA256 call sites derive protocol or identity keys from secrets and recovery material; none hashes a password.

### Password and passphrase sites

- `pkgs/id/crates/id-core/src/opaque_login.rs`: `IdOpaqueSuite` declares the OPAQUE KSF as `opaque_ke::argon2::Argon2<'static>`; the adjacent suite documentation identifies it as Argon2id with the library defaults. Registration and login use this suite.
- `pkgs/id/crates/id-core/src/key_envelope.rs`: both envelope encryption and decryption instantiate `Argon2::new(Algorithm::Argon2id, Version::V0x13, params)` and call `hash_password_into`. The parser bounds imported memory, iteration, and lane parameters before deriving a key.
- `pkgs/id/src/backup.rs`: backup creation and restore delegate passphrase wrapping and unwrapping to `id_core::key_envelope`; there is no second backup KDF.
- `pkgs/pavex/examples/realworld/conduit_core/src/routes/users/password.rs`: the example account-password path also selects `Algorithm::Argon2id` and stores/verifies PHC strings.

The key-envelope module already has round-trip and wrong-passphrase tests. They exercise its password-wrapping path; algorithm selection is additionally confirmed directly at both production call sites above.

### HKDF sites and separation from passwords

- `pkgs/id/vendor/p2panda-encryption/src/crypto/hkdf.rs` wraps HKDF-SHA256 for the vendored X3DH, ratchet, and DCGKA key schedules.
- `pkgs/id/crates/id-core/src/recovery_codes.rs` uses HKDF to derive deterministic recovery signing keys from an identity identifier and recovery seed.
- `pkgs/id/crates/id-web/src/identity.rs` uses HKDF to derive signing and encryption keys from an identity secret.

These are key derivations, not password hashes. This record covers only the password-hashing criterion; HKDF `info` labeling, RFC 5869 vectors, and a new-call-site guard remain separate acceptance work under #23709.

## Audit method

The source inventory was produced with `rg` over Rust sources for `Argon2`, `argon2`, `hash_password_into`, `PasswordHasher`, `PasswordHash`, `Hkdf::<Sha256>`, `Hkdf::`, and `hkdf(`. Each result was checked at its caller. The independent Argon2id choice in `pkgs/pavex` is included because the issue's password-hashing criterion is repository-wide.

## References

- [RFC 9106, Section 5.3: Argon2id test vectors](https://www.rfc-editor.org/rfc/rfc9106.html#section-5.3)
- `pkgs/id/crates/id-core/src/key_envelope.rs` tests: `round_trips_identity_key` and `rejects_wrong_passphrase`.
