# Android Credential Manager (1.5–1.7), Restore Credentials, Signal API & Keystore / StrongBox RKP ML-DSA-87 Attestation (2025–2026)

- **Lane:** Research Library Lane 3 — Languages, Apps & Runtimes (`Refs #20785`)
- **Last Researched:** 2027-01-02 (`BASE_SHA`: `ffaf159152d545080bc2f94c40065ae88c7a9038`)
- **Next Refresh:** 2027-04-02 (align with Google Play Zero-Tap Sign-In April 2027 milestone & `androidx.credentials` 1.7 stable)
- **Primary Targets:** `id` (Android client + Rust UniFFI/`jni-rs` boundary), `fleet` (server-side WebAuthn & Key Attestation verifiers), `launchpad`

## 1. Architecture & Evolution (2025–2026)

Android's authentication and hardware-key stack now splits cleanly into two complementary layers that never expose raw private key material to application memory:

1. **Jetpack Credential Manager (`androidx.credentials` + `credentials-play-services-auth`):** Unified client API aggregating passkeys (FIDO2/WebAuthn), passwords, federated sign-in, Restore Credentials, and W3C Digital Credentials across Android 14+ system providers and pre-U Google Play services fallback.
   - **1.5.0 (Mar 12, 2025):** Shipped **Restore Credentials** (`CreateRestoreCredentialRequest`, `GetRestoreCredentialOption`, `RestoreCredential`, `ClearCredentialStateRequest.TYPE_CLEAR_RESTORE_CREDENTIAL`), secondary autofill/keyboard credential selection (`PendingGetCredentialRequest`), `BiometricPromptData` for providers, and the `DigitalCredential` type.
   - **1.6.0 (Apr 8, 2026):** Current stable release; raised default `minSdk` from API 21 to API 23, stabilized **Passkey Conditional Create** (`CreatePublicKeyCredentialRequest.isConditional` propagation fix), **Digital Credentials issuance** (`CreateDigitalCredentialRequest`), and the **WebAuthn Signal API** (`signalCredentialState()`, Android 15+) with rate-limit signaling exceptions, plus optimized large-payload serialization.
   - **1.7.0-alpha01..alpha03 (Apr 22 – Jul 29, 2026):** Added large-payload `getCredential` support, multi-credential responses (`GetCredentialResponse.credentials: List<Credential>`), and automatic `MutableContextWrapper` context-swapping in `CredentialManager` to stop `Activity` memory leaks across configuration changes during coroutine suspensions.
   - **`credentials-e2ee:1.0.0-alpha03` (Mar 11, 2026):** Explicitly deprecated (`b/467132523`); do not build new E2EE key-derivation flows on this artifact.
2. **Android Keystore (`keystore2` in Rust), StrongBox KeyMint & Remote Key Provisioning (RKP):**
   - Cryptographic operations execute inside the system `keystore2` daemon and hardware TEE or discrete **StrongBox** Secure Element (own CPU, secure storage, TRNG, tamper resistance, secure timer, reboot notification pin). Private key bytes never enter the app process.
   - **Android 16 RKP-only mandate:** Devices launching with Android 16 support only **Remote Key Provisioning (RKP)** for attestation keys, phasing out factory-provisioned keys and enabling single-device revocation without factory key-leak blast radius.
   - **Post-Quantum ML-DSA-87 Attestation Root (Oct–Dec 2026):** Official Android Key Attestation docs (updated Dec 16, 2026) now publish a third trust anchor — `PQC Key Attestation CA1` (`ML-DSA-87`, valid Oct 30, 2026 – Oct 30, 2036) — dedicated to signing certificate chains for hardware PQC keys, while classical keys continue chaining to the RSA/ECDSA roots. A temporary legacy root JSON snapshot is provided for verifiers whose X.509 parsers cannot yet decode ML-DSA keys. Android 17 (API 37) pairs this with APK Signature Scheme v3.2 hybrid `ML-DSA-65`/`ML-DSA-87` signing.

## 2. Restore Credentials & Zero-Tap Sign-In Architecture

Google announced a Play Zero-Tap Sign-In requirement targeting **April 2027** (industry reporting of Google's Aug 2026 Play blog post; legacy Block Store apps live in production by Sep 30, 2026 are grandfathered, while no-account apps, games pending 2027 guidance, private/enterprise EMM apps, and regulated banking/fintech/healthcare apps have documented exemptions).

- **Compatibility Floor:** Android 9 (API 28)+, Google Play services `v24.22` (`242200000`)+, `androidx.credentials` `1.5.0+`. The optional WebAuthn `largeBlob` extension (up to 16 KiB of session/account metadata without a full WebAuthn server) requires GMS `26.43+`.
- **Two-Tier Silent Restore Flow:** Because Restore Credentials runs silently with no UI sheet, `CredentialManager` accepts `applicationContext`. Apps register a restore key at sign-in (`isCloudBackupEnabled = true`, falling back to `false` on `E2eeUnavailableException` and saving a local sync marker in `Context.getNoBackupFilesDir()`), then fetch `RestoreCredential` synchronously in `BackupAgent.onRestoreFinished()` (Tier 1) with an `Activity.onCreate()` first-launch fallback (Tier 2).
- **Verified Email via Digital Credentials (Apr 22, 2026):** Issuer-agnostic W3C Digital Credentials API integration lets apps retrieve a Google-issued verified email claim without OTP friction and transition directly into passkey registration.

## 3. Design Trade-Offs & Failure Modes

| Boundary / Feature | Verified Behavior | Critical Failure Mode & Mitigation |
| --- | --- | --- |
| **Restore Credentials `uv` flag** | Runs silently; Android overrides `userVerification` `"required"` to `"discouraged"`, setting `uv = false` in `authenticatorData`. | Strict WebAuthn verifiers reject `uv = false` if treated as an interactive passkey. Server MUST separate restore-key `credId` records from passkeys, support 1:N device rewrapping, and enforce server-side `credId` revocation on global sign-out. |
| **Restore Request Isolation** | `GetRestoreCredentialOption` returns `RestoreCredential` (not `PublicKeyCredential`). | Mixing `GetRestoreCredentialOption` with password/passkey options in a single `GetCredentialRequest` fails at runtime; always issue restore fetches as an isolated request. |
| **WebAuthn Signal API** | Fire-and-forget sync (`signalCredentialState()`) on Android 15+ via `androidx.credentials 1.6.0+`; returns no provider acknowledgement. | Sending a partial or accidentally empty accepted-credential list can cause providers to hide/delete valid passkeys. Treat list assembly as authoritative server state and never block UI on signal completion. |
| **StrongBox Algorithm Ceiling** | Supports RSA-2048, AES-128/256, ECDSA/ECDH P-256, HMAC-SHA256 (8–64 B), 3DES. | Requesting RSA-3072, P-384, Curve25519/Ed25519, or ML-DSA with `setIsStrongBoxBacked(true)` throws `StrongBoxUnavailableException`. Explicitly catch and fall back to TEE (`KeyInfo.getSecurityLevel()`). |
| **Key Attestation Verification** | Server parses X.509 chain, optional CBOR Provisioning Info extension, and ASN.1 Key Attestation extension, checking `https://android.googleapis.com/attestation/status`. | **Never verify on-device.** Only trust the *first* key attestation extension nearest the root (ignore attacker-appended leaf extensions). Convert `X509Certificate.getSerialNumber()` to lowercase base-16 hex with leading zeros stripped even when digits are all `0-9`. Enforce validity dates on short-lived RKP certs while keeping expired pre-2021 factory roots (`SERIALNUMBER=f92009e853b6b045`) valid unless revoked. |

## 4. Rust JNI / UniFFI & Cross-Platform Implications

- **Keep Keystore & CredentialManager on Kotlin/JVM:** Because `keystore2` private keys cannot be exported into Rust memory and `CredentialManager` requires Android `Context` / coroutine lifecycle integration, `id`'s Rust core should **never** attempt raw `dlopen`/NDK access to Keystore. Instead, expose a minimal Kotlin-implemented callback trait across UniFFI (`0.32+`) or `jni-rs` (`0.22+`) for `sign_with_hardware_key`, `get_attestation_chain`, and `fetch_restore_credential`.
- **Rust Backend Verification:** Verify WebAuthn assertions (`SHA256withECDSA`), ASN.1 attestation extensions, CBOR provisioning info, and Google's JSON CRL on the Rust backend (`fleet`/`id` server), auditing X.509 crates for ML-DSA-87 root compatibility before Android 17 PQC chains roll out.
- **Custom Tabs / OIDC Handoff:** Never pass raw access/refresh tokens in front-channel URLs after silent restore; mint a short-lived single-use session-transfer ticket over the restored native back-channel before launching Custom Tabs.
- **Wasm / Multiplatform Parity:** Browser targets pair WebAuthn + W3C Digital Credentials + Web Signal API, while Apple platforms (iOS/macOS 26.2+) use `ASCredentialDataManager` (replacing 26.0's deprecated `ASCredentialUpdater`). Abstracting a thin platform identity adapter keeps `id`'s shared Rust session state uniform across Android, Apple, and Wasm.

## 5. Concrete Relevance to `developing-today/code`

- **`id` (Android):** Pin `androidx.credentials` `1.6.0` (evaluating `1.7.0` once stable for the `MutableContextWrapper` leak fix), implement dual-clear sign-out (`ClearCredentialStateRequest` + `TYPE_CLEAR_RESTORE_CREDENTIAL` + `getNoBackupFilesDir()` marker cleanup), and wire `BiometricPrompt.CryptoObject` to TEE/StrongBox keys rather than software-wrapped secrets.
- **`fleet` / Auth Backends:** Separate restore-key `credId` tables (`uv = false` allowed only for restore keys), adopt Google's official Kotlin Key Attestation verification logic (or audited Rust equivalent) with base-16 CRL lookup and RKP expiration enforcement, and add `PQC Key Attestation CA1` (`ML-DSA-87`) parsing tests ahead of Android 17 hardware rollouts.

## 6. Sibling Catalog Cross-Links

- [Android 17 ART, 16 KB Page Size & Rust JNI ABI](android-17-art-16kb-page-size-and-rust-jni-abi-2026.md)
- [Android 17 WebView GPU & UniFFI Kotlin Coroutines](android-17-webview-gpu-and-uniffi-kotlin-coroutines-2026.md)
- [jni-rs 0.22.0–0.22.5 AttachGuard, Pending Exceptions & Android MUTF-8](jni-rs-0220-to-0225-2026-attachguard-pending-exception-ub-bind-java-type-android-mutf8-and-vs-uniffi-diplomat-for-id-android-2026.md)
- [UniFFI 0.32 & Diplomat 0.17 Rust FFI Refresh](uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)
- [AGP 9.5–9.6 & Gradle 9.9.3–9.9.4 for id Android](agp-95-to-96-and-gradle-993-to-994-dec-2026-kgp-250-split-ksp-decoupling-on-device-coverage-markdown-reports-and-memory-budgets-for-id-android-2026.md)
- [Android NDK r29–r31 Beta 1 (API 37)](android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md)

## 7. Primary Sources & Citations

- [Jetpack `androidx.credentials` Release Notes (1.5.0–1.7.0-alpha03)](https://developer.android.com/jetpack/androidx/releases/credentials) (Verified fact: release dates, API additions, `credentials-e2ee` deprecation)
- [About Restore Credentials — Android Developers](https://developer.android.com/identity/sign-in/restore-credentials) (Verified fact: E2EE backup prerequisites, Block Store namespace isolation)
- [Implement Restore Credentials with Credential Manager — Android Developers](https://developer.android.com/identity/sign-in/restore-credentials-implementation) (Verified fact: `uv = false` override, Tier 1/Tier 2 restore, `largeBlob` GMS `26.43+`, dual clear)
- [Streamline User Journeys with Verified Email via Credential Manager (Apr 22, 2026)](https://developer.android.com/blog/posts/streamline-user-journeys-with-verified-email-via-credential-manager) (Verified fact: Digital Credentials API verified email launch)
- [Android Keystore System — Android Developers](https://developer.android.com/privacy-and-security/keystore) (Verified fact: StrongBox hardware requirements and algorithm subset)
- [Verify Hardware-Backed Key Pairs with Key Attestation (Updated Dec 16, 2026)](https://developer.android.com/privacy-and-security/security-key-attestation) (Verified fact: Android 16 RKP-only mandate, `PQC Key Attestation CA1` ML-DSA-87 root, CRL base-16 hex rule, first-extension rule)
- [APK Signature Scheme v3.2 — AOSP Security](https://source.android.com/docs/security/features/apksigning/v3-2) (Verified fact: Android 17 API 37 hybrid ML-DSA-65/ML-DSA-87 APK signing)
- [Corbado WebAuthn Signal API Native Guide](https://docs.corbado.com/passkey-ui-flows/native/signal-api) (Community/vendor engineering guidance: Android 15+ / Apple 26.2 `ASCredentialDataManager` matrix, empty-list hazard)
- [Zero-Tap Sign-In Restoration Guide (Dec 15, 2026)](https://proandroiddev.com/zero-tap-sign-in-restoration-a-complete-guide-for-android-developers-c9cdd7ad6739) (Community reporting: April 2027 Play requirement & category exemptions)
