# WebAuthn Level 3 (W3C Rec, Aug 2026), CTAP 2.3 & FIDO2 `prf` Extension for Local-First E2EE Key Wrapping in `id` and `Launchpad`

- **Status**: `r2` (Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [keyhive-06-keyline-causal-encryption-canonical-codec-app-public-pattern-and-beekem-benchmarks-2026.md](./keyhive-06-keyline-causal-encryption-canonical-codec-app-public-pattern-and-beekem-benchmarks-2026.md)
  - [evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md)
  - [signal-spqr-triple-ratchet-ml-kem-braid-hax-fstar-ccs26-and-machine-code-verification-vs-keyhive-beekem-for-id-2026.md](./signal-spqr-triple-ratchet-ml-kem-braid-hax-fstar-ccs26-and-machine-code-verification-vs-keyhive-beekem-for-id-2026.md)
  - [openmls-09-vs-keyhive-and-vodozemac-for-id-group-encryption-2026.md](./openmls-09-vs-keyhive-and-vodozemac-for-id-group-encryption-2026.md)
  - [ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)
  - [biscuit-auth-datalog-offline-capabilities-rust-wasm-2026.md](./biscuit-auth-datalog-offline-capabilities-rust-wasm-2026.md)

## 1. Standards & 2025–2026 Evolution (WebAuthn Level 3 & CTAP 2.3)

**WebAuthn Level 3** became a **W3C Recommendation on August 25, 2026** (five years after Level 2), paired with FIDO Alliance's **CTAP 2.3** (`FIDO_2_3`, Proposed Standard February 26, 2026) and **MDS 3.1.1** (January 5, 2026) ([FIDO2 Explained: WebAuthn & CTAP, Oct 2026](https://safeguard.sh/resources/blog/fido2-explained-webauthn-and-ctap-how-the-authenticator-protocol-works), [WebAuthn Level 3 Overview](https://guptadeepak.com/webauthn-level-3-whats-new-in-the-passkey-standard/), [Passkeys & WebAuthn Level 3 Guide](https://axonixtools.com/blog/passkeys-webauthn-level-3-guide/)).

While Level 2 already delivered phishing-resistant origin-bound public-key login, Level 3 codifies five protocol primitives critical for local-first E2EE applications:

1. **The `prf` (Pseudo-Random Function) Extension**: Lets a Relying Party pass a 32-byte salt during `navigator.credentials.get()` (and `create()` on newer clients) and receive a deterministic 32-byte secret derived inside the authenticator (`HMAC-SHA256(device_secret, salt)` via CTAP `hmac-secret`), bound to the credential + RP ID + salt, without the private key ever leaving the secure element ([Corbado PRF Guide, updated Dec 2026](https://www.corbado.com/blog/passkeys-prf-webauthn), [Passkey PRF Backup Architecture](https://praveenperera.com/blog/passkey-prf-bitcoin-wallet-backup/)).
2. **Related Origin Requests (`/.well-known/webauthn`)**: Allows a single passkey to span an explicit list of related domains published over HTTPS, avoiding unsafe wildcard subdomain trust ([FIDO2 Explained](https://safeguard.sh/resources/blog/fido2-explained-webauthn-and-ctap-how-the-authenticator-protocol-works)).
3. **The Signal API**: Lets applications notify authenticators/password managers when a credential is revoked or renamed, keeping local passkey lists synchronized.
4. **`getClientCapabilities()`**: Standardized capability discovery replacing fragile user-agent sniffing.
5. **Backup Eligibility (`BE`) & Backup State (`BS`) Flags + JSON Serialization Helpers**: Lets clients distinguish hardware-bound vs. cloud-synced passkeys and serialize WebAuthn payloads cleanly.

## 2. Cross-Platform Support Matrix (December 2026)

A functioning PRF flow requires cooperation across **every layer**: browser, OS credential manager, and authenticator/password manager ([Corbado PRF Matrix, updated Dec 2026](https://www.corbado.com/blog/passkeys-prf-webauthn)):

| Platform                       | Platform Authenticator & Browser Support (Dec 2026)                                                                                                                                                                                                           | Key Caveats & Minimum Floors                                                                                                                                                                                       |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Android (9+ / 14+)**         | Broadest support: Google Password Manager includes PRF by default across Chrome, Edge, Samsung Internet, and **Firefox 149+** (closed final Android gap Mar 2026). Third-party providers (1Password, Bitwarden) supported via Android 14+ Credential Manager. | Third-party providers return their own PRF evaluation; always check `getClientExtensionResults().prf`.                                                                                                             |
| **macOS 15+ & iOS 18.4+**      | iCloud Keychain PRF works across Safari 18+, Chrome 132+, and Firefox 139+.                                                                                                                                                                                   | **Hard floor: block iOS 18.0–18.3** due to earlier PRF data-loss bugs fixed in iOS 18.4 (Mar 31, 2025). Safari 26.4 (Mar 2026) added hardware security-key PRF, but two open WebKit bugs still affect common keys. |
| **Windows 11 (`24H2`/`25H2`)** | Windows Hello began returning PRF values in **February 2026** (Firefox 148+ first; Chrome 147 added PRF-on-create). Third-party passkey providers added in Nov 2025.                                                                                          | Older Windows 10/11 builds require a third-party passkey provider or hardware security key.                                                                                                                        |
| **Linux Desktop**              | Hardware FIDO2/CTAP2 (`hmac-secret`) keys work in Chrome/Firefox; third-party managers (Bitwarden, 1Password, Passbolt Dec 2026) fill the platform-authenticator gap.                                                                                         | No uniform OS-native synced passkey vault; must provide passphrase/recovery-key fallback.                                                                                                                          |

Compared to `largeBlob` (which is iOS-only and unsupported on Android, with tight blob-size limits), `prf` is the **only viable cross-platform WebAuthn primitive** for E2EE key derivation across Android, iOS, macOS, and Windows ([Passkey PRF Backup Architecture](https://praveenperera.com/blog/passkey-prf-bitcoin-wallet-backup/)).

## 3. Design Trade-Offs & Critical Failure Modes

- **Catastrophic Failure Mode — Using PRF Output Directly as the Root Encryption Key**:
  - WebAuthn spec editor **Tim Cappalli warned in February 2026** that overloading an authentication credential as the sole encryption root means **deleting a passkey silently and permanently destroys all encrypted local data and backups** ([WebAuthn Level 3 Overview](https://guptadeepak.com/webauthn-level-3-whats-new-in-the-passkey-standard/)).
  - **Mandatory Mitigation (Decoupled Master-Key Wrapping)**: Never encrypt user documents or CRDT logs directly with `prf_key`. Generate a random local 256-bit **Master Key**, derive a KEK via `HKDF(PRF(passkey, random_32B_salt))`, and **wrap** the Master Key with AEAD (e.g., AES-256-GCM or XChaCha20-Poly1305) ([Passkey PRF Backup Architecture](https://praveenperera.com/blog/passkey-prf-bitcoin-wallet-backup/)). Because the Master Key is decoupled from any single passkey, users can attach multiple passkeys (hardware key + synced passkey + recovery mnemonic) as independent wrappers and re-wrap seamlessly if one passkey is deleted.
- **Provider / RP-ID Lock-In & Migration Hazard**:
  - PRF output is bound to the exact RP ID and credential secret; migrating domains without `Related Origin Requests` (`/.well-known/webauthn`) or switching from a non-exportable platform passkey breaks direct re-derivation unless an independent recovery wrap exists.
- **Curve & Algorithm Separation**:
  - WebAuthn authenticators sign on NIST **P-256 (`secp256r1`)**, whereas local-first P2P stacks (`Iroh`, `Willow`, `Keyhive`, `Evolu`) use **Ed25519 / X25519 / ML-KEM-768 / BLAKE3**. Using PRF strictly as a **KEK wrapper** over the app's native Ed25519/Keyhive/Evolu master key cleanly isolates P-256 authenticator constraints from the P2P cryptographic stack.

## 4. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: W3C WebAuthn Level 3 Recommendation date (Aug 25, 2026), CTAP 2.3 (Feb 26, 2026), MDS 3.1.1 (Jan 5, 2026), `prf` extension semantics, Related Origin Requests (`/.well-known/webauthn`), Signal API, `getClientCapabilities()`, BE/BS flags, iOS 18.4 fix floor, Windows Hello Feb 2026 PRF rollout, Firefox 148/149 + Chrome 147 + Safari 26.4 milestones, and Tim Cappalli's Feb 2026 passkey-deletion warning are verified from primary standards summaries and Corbado's Dec 2026 browser/OS matrix.
- **Ecosystem Adoption Reports**: Production PRF usage at Bitwarden, 1Password, Dashlane, Passbolt, and WhatsApp backups and FIDO's 2025/2026 passkey enrollment figures come from vendor/industry reports.
- **Speculation / Forward-Looking**: Exact timeline for WebKit fixing the two remaining Safari 26.4 hardware security-key PRF bugs and Linux desktop platform-authenticator standardization remain open; always keep passphrase/recovery-key fallback active.

## 5. Concrete Relevance & Recommendations for `id` and `Launchpad`

1. **Adopt Decoupled PRF Master-Key Wrapping for `id` Web & Android Vault Unlock**:
   - In `id` (pairing `Keyhive` / `Evolu` / `Iroh` identity keys), treat WebAuthn `prf` strictly as a **biometric KEK wrapper** over `id`'s native 256-bit Master Key—never as the raw root key. Always require at least one secondary recovery wrapper (BIP-39-style recovery code or second device/YubiKey) before allowing cloud-synced encrypted backup of the wrapped vault.
2. **Gate Client Features with `getClientCapabilities()` + Explicit OS Floor Checks**:
   - Use `PublicKeyCredential.getClientCapabilities()` to detect `extension:prf` cleanly, explicitly refuse PRF-only vault creation on `iOS 18.0–18.3` (requiring `>= 18.4`), and fall back gracefully to Argon2id passphrase wrapping on Linux desktops or unsupported browsers.
3. **Publish `/.well-known/webauthn` Across `Launchpad` & `id` Hosted Domains**:
   - Use WebAuthn Level 3 Related Origin Requests so a single user passkey works seamlessly across `id` and `Launchpad` web origins without wildcard subdomain risk, and wire the Signal API to prune revoked device credentials.

## 6. Primary Citations

- [FIDO2 Explained: WebAuthn Level 3 (Aug 25, 2026), CTAP 2.3 & MDS 3.1.1 (Oct 23, 2026)](https://safeguard.sh/resources/blog/fido2-explained-webauthn-and-ctap-how-the-authenticator-protocol-works)
- [WebAuthn Level 3: What's New in the Passkey Standard (Aug 20, 2026)](https://guptadeepak.com/webauthn-level-3-whats-new-in-the-passkey-standard/)
- [Passkeys and WebAuthn Level 3 Guide (Sep 27, 2026)](https://axonixtools.com/blog/passkeys-webauthn-level-3-guide/)
- [Corbado: Passkeys & WebAuthn PRF for End-to-End Encryption (Updated Dec 2026)](https://www.corbado.com/blog/passkeys-prf-webauthn)
- [Praveen Perera: Universal E2EE Backup with WebAuthn PRF Decoupled Master Key (Dec 2025)](https://praveenperera.com/blog/passkey-prf-bitcoin-wallet-backup/)
- [Confer Blog: Making End-to-End Encrypted Apps Feel Like Logging In with Passkey PRF (Dec 2025)](https://confer.to/blog/2025/12/passkey-encryption/)
