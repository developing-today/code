# Research Supplement: Hardware-Backed Keys, TPM 2.0 Sealing, and YubiKey PIV/FIDO2 (Track E: E37-E39)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track E (E37 TPM 2.0 sealed keys, PCR-bound attestation, and Linux systemd-creds/tpm2-tss protection, E38 YubiKey PIV and FIDO2 resident credentials for hardware-backed identity and signing, E39 software-to-hardware key migration, non-exportable key backup, and degraded-device recovery UX)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID nodes and user clients hold long-lived signing keys, capability roots, and encrypted local storage keys. Storing raw private keys as plaintext files on disk makes any local file-read bug or backup leak catastrophic, yet naive hardware-key designs lock users out whenever a motherboard or USB token fails:

1. How do TPM 2.0 sealing and `systemd-creds` protect unattended server keys on Linux without breaking routine kernel or firmware updates?
2. How do YubiKey PIV and FIDO2 differ for user-present signing, SSH/Git authentication, and browser-to-CLI identity portability?
3. How should ID design enrollment, secondary-key backup, and degraded-device recovery when primary private keys are hardware-bound and non-exportable?

## 2. Primary Source Findings

### 2.1 TPM 2.0 Sealing and `systemd-creds` (E37)

The TCG TPM 2.0 Library Specification defines a hardware root of trust capable of generating non-exportable keys, sealing symmetric secrets to Platform Configuration Register (PCR) policies, and signing remote attestation quotes (see [TCG TPM 2.0 Library Specification](https://trustedcomputinggroup.org/resource/tpm-library-specification/) and [tpm2-tss Software Stack](https://github.com/tpm2-software/tpm2-tss)).

On modern Linux hosts, `systemd-creds encrypt --with-key=host+tpm2` seals service credentials directly to the local TPM 2.0 (optionally bound to PCRs or signed PCR policies via `systemd-pcrlock`) and injects decrypted secrets into a service's private `ramfs` directory (`CREDENTIALS_DIRECTORY`) at startup (see [systemd-creds Manual](https://www.freedesktop.org/software/systemd/man/latest/systemd-creds.html)).

- **PCR fragility pitfall**: Binding directly to raw PCR 4/7/9 values breaks automatic unsealing after legitimate kernel or bootloader updates unless signed PCR policies or `pcrlock` predictions are used, or the deployment binds to TPM presence (PCR-free hardware binding) for anti-exfiltration of disk images.

### 2.2 YubiKey PIV vs. FIDO2 Hardware Identity (E38)

Hardware tokens such as YubiKey expose two distinct cryptographic interfaces suited to different ID roles (see [Yubico PIV Developer Documentation](https://developers.yubico.com/PIV/) and [Yubico FIDO2 Developer Documentation](https://developers.yubico.com/FIDO2/)):

- **PIV (Personal Identity Verification / smart card)**: Provides fixed X.509/asymmetric key slots (Authentication `9a`, Digital Signature `9c`, Key Management `9d`, Card Authentication `9e`) accessible via PC/SC and PKCS#11, with configurable PIN and physical touch policies. Well-suited for CLI signing, TLS client auth, and native desktop tools, though browsers cannot talk directly to PIV without OS middleware.
- **FIDO2 / CTAP2**: Provides origin-scoped, phishing-resistant authentication and resident credentials (`ed25519` / `ES256`), natively supported across browsers, OS passkey managers, and OpenSSH `sk-ed25519` keys. Ideal for web-facing ID authentication and cross-device user presence verification.

### 2.3 Non-Exportable Key Backup and Recovery UX (E39)

Because hardware-generated private keys cannot be copied off a TPM or security key by design, "back up your private key" is impossible -- recovery must be modeled at the **identity/capability delegation layer** rather than the raw key-file layer:

- **Multi-device keyrings**: Treat each hardware token or TPM-sealed device as a revocable **device subkey** authorized under a user's root identity or multi-signature policy, rather than the sole root key.
- **Explicit secondary factor**: Prompt users during enrollment to register at least two independent credentials (e.g., primary hardware token + offline paper recovery seed or secondary security key) and surface revocation status clearly in the UI.
- **Graceful software fallback**: On hosts without a TPM 2.0 or hardware token, isolate keys behind OS keychains (macOS Keychain, Windows DPAPI/CNG, Linux Secret Service) with clear trust-tier indicators rather than silently falling back to world-readable files.

## 3. Design Implications for ID

| Deployment Context         | Recommended Hardware Binding                                                  | Recovery / Migration Pattern                                                   |
| :------------------------- | :---------------------------------------------------------------------------- | :----------------------------------------------------------------------------- |
| Unattended Linux ID host   | `systemd-creds` with TPM 2.0 binding (avoid brittle raw PCR locks by default) | Keep sealed host key as a rotatable node subkey; re-enroll on motherboard swap |
| Interactive web + CLI user | FIDO2 / WebAuthn passkeys for web + `sk-ed25519` / PIV for CLI signing        | Require 2+ enrolled device keys or an offline recovery phrase at setup         |
| Capability root authority  | Hardware-backed root key with touch-required policy (`9c` PIV or FIDO2)       | Delegate short-lived, revocable device certificates to daily-driver machines   |
| Non-TPM dev / CI host      | Explicit software-keystore tier flagged in node metadata                      | Never mix dev software keys into production trust roots                        |

## 4. Open Questions and Follow-Up Hooks

- Should ID's key-management abstraction expose a unified `Signer` trait covering software Ed25519, PKCS#11/PIV, and CTAP2/FIDO2 backends so protocol layers stay agnostic to key custody?
- How should ID's node-health diagnostics distinguish between a TPM-sealed key, an OS-keychain key, and an unencrypted file key?

## 5. Primary Sources

1. [TCG TPM 2.0 Library Specification](https://trustedcomputinggroup.org/resource/tpm-library-specification/)
2. [tpm2-tss (TPM 2.0 Software Stack)](https://github.com/tpm2-software/tpm2-tss)
3. [systemd-creds Manual](https://www.freedesktop.org/software/systemd/man/latest/systemd-creds.html)
4. [Yubico PIV Developer Documentation](https://developers.yubico.com/PIV/)
5. [Yubico FIDO2 Developer Documentation](https://developers.yubico.com/FIDO2/)
   | Deployment Context | Recommended Hardware Binding | Recovery / Migration Pattern |
   | :--- | :--- | :--- |
   | Unattended Linux ID host | `systemd-creds` with TPM 2.0 binding (avoid brittle raw PCR locks by default) | Keep sealed host key as a rotatable node subkey; re-enroll on motherboard swap |
   | Interactive web + CLI user | FIDO2 / WebAuthn passkeys for web + `sk-ed25519` / PIV for CLI signing | Require 2+ enrolled device keys or an offline recovery phrase at setup |
   | Capability root authority | Hardware-backed root key with touch-required policy (`9c` PIV or FIDO2) | Delegate short-lived, revocable device certificates to daily-driver machines |
   | Non-TPM dev / CI host | Explicit software-keystore tier flagged in node metadata | Never mix dev software keys into production trust roots |
