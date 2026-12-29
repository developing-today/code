# `age` `v1.3.0`–`v1.4.0` and `rage` (2025–2026): Post-Quantum-by-Default `mlkem768x25519` HPKE, `tagv2` Hardware Plugin Stanzas, Detached Headers, `DecryptReaderAt`, and Plugin RCE Hardening for `id`, `fleet`, and Nix

- **Catalog Lane**: `decentralization-and-protocols` (Research Library Lane 2)
- **Last Verified**: 2026-12-27
- **Primary Upstream Release Floor**: `FiloSottile/age` **`v1.4.0`** (December 2026; "post-quantum by default")
- **Primary Sources**:
  - [`FiloSottile/age` GitHub Releases (`v1.0.0` – `v1.4.0`)](https://github.com/FiloSottile/age/releases)
  - [`FiloSottile/age` Repository & Format Overview](https://github.com/filosottile/age)
  - [`FiloSottile/age` Discussion #618 (`age-inspect` Header Size Breakdown)](https://github.com/FiloSottile/age/discussions/618)
  - [`RUSTSEC-2024-0432` (`rage` Malicious Plugin Name Arbitrary Binary Execution)](https://rustsec.org/advisories/RUSTSEC-2024-0432.html)
  - [Dromas Protocol Reference (`C2SP age v1.1.0` & `draft-ietf-hpke-pq-03` KEM Pinning)](https://dromas.dev/protocol/)
- **Related Catalog Notes**:
  - [IETF X-Wing draft-11 & HPKE RFC 9180: ML-KEM-768 + X25519 Hybrid KEM, MAL-BIND Seed Rules, and `rust-hpke`](./ietf-x-wing-draft-11-and-hpke-rfc9180-ml-kem-768-x25519-hybrid-kem-mal-bind-seed-rules-and-rust-hpke-for-id-and-fleet-2026.md)
  - [Sigsum v2, C2SP `tlog-witness` v1.1, ML-DSA-44, and `tlog-tiles`](./sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md)
  - [Trillian Tessera & C2SP `tlog-tiles`: Transparent Keyservers and Static Object Storage](./trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md)
  - [WebAuthn Level 3 (W3C Rec Aug 2026), CTAP 2.3, and FIDO2 PRF Extension for Local-First E2EE Key Wrapping](./webauthn-level-3-w3c-rec-aug-2026-ctap-23-and-fido2-prf-extension-for-local-first-e2ee-key-wrapping-in-id-and-launchpad-2026.md)
  - [Mullvad `gotatun` 0.1–0.10.3 & Rosenpass 0.2.3: Rust Userspace WireGuard, DAITA, and PQ PSK Rotation](./mullvad-gotatun-01-to-0103-and-rosenpass-023-2025-2026-rust-userspace-wireguard-daita-aws-lc-rs-security-hardening-and-pq-psk-rotation-for-fleet-and-homelab-2026.md)
  - [BLAKE3 1.8.9 `hazmat` & `bao-tree` Verified Streaming for `id` and Nix Cache](./starter-blake3-189-hazmat-and-bao-tree-verified-streaming-for-id-and-nix-cache-2026.md)

---

## 1. Executive Summary

Between **December 2024 (`v1.2.1`)** and **December 2026 (`v1.4.0`)**, the `age` file-encryption format (`age-encryption.org/v1`, governed via C2SP) underwent its most consequential cryptographic transition since `v1.0.0`. In **`v1.3.0` (Dec 27, 2025)**, `FiloSottile/age` introduced native hybrid post-quantum recipients (`mlkem768x25519`, HPKE-based `age1pq1...` / `AGE-SECRET-KEY-PQ-1...`), built-in hardware-plugin recipients (`age1tag1...`, `age1tagpq1...`), random-access **`DecryptReaderAt`**, **detached headers** (`ExtractHeader` / `DecryptHeader` / `NewInjectedFileKeyIdentity`), and **`age-inspect(1)`**. Less than a year later, **`v1.4.0` (Dec 2026)** flipped **`age-keygen` to post-quantum by default**, began warning on _any_ legacy X25519/SSH recipient use, deprecated legacy Go recipient APIs, and replaced v1 hardware tag stanzas with **`p256tagv2` / `mlkem768p256tagv2`** to close a `2^32` brute-force recipient-linkability flaw.

For **`developing-today/code`** (`id`, `fleet`, `launchpad`, and Nix `agenix`/`sops-nix` secrets), `age v1.4.0` is directly actionable on three fronts:

1. **Harvest-now-decrypt-later (HNDL) migration**: Any long-lived encrypted backups, `agenix`/`sops-nix` Nix secrets, or `id` vault exports still encrypted solely to classical `age1...` (X25519) or `ssh-ed25519` keys should migrate to `age1pq1...` (`mlkem768x25519`) and re-encrypt.
2. **Random-access & delegated-unwrap architectures**: `DecryptReaderAt` (compatible with `zip.NewReader` over encrypted archives) and detached headers (`ExtractHeader` + `NewInjectedFileKeyIdentity`) let `fleet`/`id` separate metadata/key-unwrapping (e.g., KMS, hardware token, or FIDO2 PRF) from streaming bulk encrypted blobs.
3. **Strict Rust (`rage`) / Go (`age`) parity check before flipping**: Because `age v1.4.0` emits `mlkem768x25519` and `tagv2` stanzas by default, mixed Go/Rust pipelines (`sops`, `agenix`, `rage`) must verify that every decryptor in the chain supports C2SP `age v1.1.0` PQ stanzas (or ship the `age-plugin-pq` / `age-plugin-tagpq` compatibility plugins) before rotating production keys.

---

## 2. Release & Security Evolution (`v1.2.0` – `v1.4.0`)

| Release                                  | Date            | Headline Capabilities & Spec Changes                                                                                                                                                                                                                                                                                                                                                                                                                         | Security / Breaking Notes                                                                                                                                                                                                                                                                                                    |
| :--------------------------------------- | :-------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v1.2.0`**                             | June 16, 2024   | Go `filippo.io/age/plugin` client API; **`RecipientWithLabels`** interface (`WrapWithLabels`) enforcing identical recipient label sets at encrypt time.                                                                                                                                                                                                                                                                                                      | Prevents silently mixing `postquantum`-labeled recipients with classical recipients (or authenticated recipients with unauthenticated ones).                                                                                                                                                                                 |
| **`v1.2.1`**                             | Dec 18, 2024    | Security patch restricting plugin names strictly to `[A-Za-z0-9+-._]`.                                                                                                                                                                                                                                                                                                                                                                                       | Fixes **`GHSA-32gq-x56h-299c`** (mirrored in Rust `rage` as **`RUSTSEC-2024-0432`** / **`GHSA-4FG7-VXC8-QX5W`**): malicious plugin names, recipients, or identities could trigger arbitrary binary execution.                                                                                                                |
| **`v1.3.0` / `v1.3.1`**                  | Dec 27–28, 2025 | Native **`mlkem768x25519`** PQ recipients (`age1pq1...`, `AGE-SECRET-KEY-PQ-1...`, C2SP spec + CCTV vectors); built-in hardware-plugin recipients (`age1tag1...`, `age1tagpq1...`); **`DecryptReaderAt`** + **`EncryptReader`**; **detached headers** (`ExtractHeader`, `DecryptHeader`, `NewInjectedFileKeyIdentity`); **`age-inspect(1)`** (`--json`); Go plugin server framework + `batchpass` plugin; binary-to-TTY refusal.                             | `v1.3.1` restored downstream version injection; `mlkem768x25519` single-recipient binary header is `1,627 bytes` (`+32 bytes` encryption overhead).                                                                                                                                                                          |
| **`v1.3.2`**                             | Aug 29, 2026    | Input/DoS hardening; prebuilt binaries for `windows/arm64` & `darwin/amd64`; release archives bundle compatibility plugins (`age-plugin-pq`, `age-plugin-tag`, `age-plugin-tagpq`).                                                                                                                                                                                                                                                                          | Rejects headers `>2 MiB` or `>1024` recipients, malformed SSH keys in recipient files, and non-UTF-8 plaintext written to a terminal (`-o -` override).                                                                                                                                                                      |
| **`v1.4.0`** ("post-quantum by default") | Dec 2026        | **`age-keygen` defaults to PQ keys (`age1pq1...`)**; warns on all legacy non-PQ key use; **`p256tagv2` & `mlkem768p256tagv2`** stanzas (`Recipient.TagV2`); Go legacy recipient API deprecations (`ParsePostQuantumRecipients`, `tag.ParseHybridRecipient`); `ScryptRecipient` carries `postquantum` label; `age-inspect` ignores `rage`'s random grease stanzas; **zero allocations per decryption chunk (`#753`)**; `.proof` release provenance artifacts. | **Breaking for hardware plugins**: v1 `age1tag1...`/`age1tagpq1...` plugins must update to decrypt `tagv2` stanzas. Also fixes unbounded armor line buffering (`#756`), refuses writing `>1024` recipients (`#767`), refuses overwriting stdin (`#766`), and strips terminal control characters from plugin errors (`#769`). |

---

## 3. Cryptographic & Protocol Deep Dive

### 3.1 `mlkem768x25519` Hybrid HPKE & C2SP `age v1.1.0` Pinning

- **Wire primitive**: Defined in **C2SP `age v1.1.0`** using the hybrid **`MLKEM768-X25519`** KEM from `draft-ietf-hpke-pq-03` (pinned by conformance test vectors in CCTV regardless of later draft edits), wrapping the 16-byte `age` file key inside an `mlkem768x25519` header stanza while leaving the streaming STREAM/ChaCha20-Poly1305 payload format (`64 KiB` chunks, rejecting empty final chunks since `v1.1.0`) unchanged.
- **Overhead**: Measured via `age-inspect` (`FiloSottile/age#618`), a single `mlkem768x25519` recipient produces a **`1,627-byte` binary header** (plus `32 bytes` of STREAM payload encryption overhead; ASCII armor adds ~33% overhead). For small Nix secrets or vault blobs, ~1.6 KB per recipient is negligible; for huge multi-recipient headers, `v1.3.2`/`v1.4.0` cap headers at `2 MiB` and `1,024` recipients.
- **Policy enforcement via `RecipientWithLabels`**: `mlkem768x25519`, `mlkem768p256tagv2`, and `scrypt` (passphrase) recipients emit the `"postquantum"` label. Because `Encrypt` requires every recipient in a single file to return an identical label set, `age` **structurally blocks accidental PQ downgrades** (e.g., adding a classical `ssh-ed25519` or legacy `age1...` recipient alongside an `age1pq1...` recipient fails closed).

### 3.2 Hardware Plugin `tagv2` Stanzas (`p256tagv2` / `mlkem768p256tagv2`)

In `v1.3.0`, built-in `age1tag1...` and `age1tagpq1...` recipients allowed encrypting to hardware tokens (`age-plugin-yubikey`, `age-plugin-tpm`, `age-plugin-se`) without requiring the plugin binary on the encrypting machine. In `v1.4.0`, FiloSottile replaced the v1 stanzas with **`p256tagv2`** and **`mlkem768p256tagv2`** because the v1 tag allowed an attacker—without knowing the recipient public key—to link multiple encrypted files belonging to the same recipient by brute-forcing `2^32` tag values.

- **Migration gotcha**: Existing hardware plugins must be upgraded to implement `Recipient.TagV2` before they can decrypt files encrypted by `age v1.4.0`.

### 3.3 Random-Access (`DecryptReaderAt`) & Detached Headers

- **`DecryptReaderAt` (`v1.3.0`)**: Exploits `age`'s fixed `64 KiB` ChaCha20-Poly1305 STREAM chunking to provide `io.ReaderAt` seeking decryption without buffering the entire plaintext—allowing `zip.NewReader` (or cartridge/bundle index readers) to seek directly into encrypted archives.
- **Detached Headers (`ExtractHeader`, `DecryptHeader`, `NewInjectedFileKeyIdentity`)**: Splits file-key unwrapping from bulk payload decryption. A coordinator or hardware-backed service can unwrap the small header (~1.6 KB) and inject the 16-byte file key into a worker streaming gigabytes of ciphertext from object storage (Cloudflare R2 / S3 / Iroh blobs) without ever routing the bulk payload through the key-unwrapping boundary.

### 3.4 `age` (Go) vs. `rage` (Rust) Interoperability & Hardening

- Both ecosystems shared the Dec 2024 plugin-name arbitrary binary execution bug (`GHSA-32gq-x56h-299c` in Go `age`, `RUSTSEC-2024-0432` / `GHSA-4FG7-VXC8-QX5W` in Rust `rage`).
- `rage` appends random grease stanzas to headers by default; `age-inspect` in `v1.4.0` explicitly ignores these grease stanzas instead of reporting `"unknown"`.
- **Interoperability caution (2026)**: `FiloSottile/age` is the reference implementation that shipped `mlkem768x25519` (`v1.3.0`), `tagv2`, and PQ-by-default (`v1.4.0`) first. Before switching Rust-only or mixed `rage`/`sops`/`agenix` workflows to `age1pq1...` or `tagv2`, verify that the pinned `rage` crate version implements C2SP `age v1.1.0` PQ stanzas or install the `age-plugin-pq` / `age-plugin-tagpq` compatibility plugins.

---

## 4. Failure Modes & Operational Risks

1. **Silent Breakage on Mixed Toolchains**: Upgrading developer laptops to `age v1.4.0` generates `age1pq1...` keys by default; older CI runners, NixOS hosts running older `rage`/`age <1.3`, or unpatched `age-plugin-yubikey` / `age-plugin-tpm` binaries will fail to decrypt `mlkem768x25519` or `mlkem768p256tagv2` files.
2. **Recipient-Label Rejection in Multi-Key Vaults**: Because `RecipientWithLabels` forbids mixing `"postquantum"` recipients with classical `ssh-ed25519` host keys, `agenix`/`sops-nix` configs that encrypt a secret simultaneously to a developer's new `age1pq1...` key and a NixOS server's classical `ssh-ed25519` host key will fail at encrypt time until host keys also move to PQ `age1pq1...` (or TPM `age1tagpq1...`).
3. **Unauthenticated Encryption Scope**: `age` intentionally provides **anonymous encryption, not sender authentication**. For verifiable software artifacts or Nix/arcade bundles, pair `age` confidentiality with **Sigsum / C2SP `tlog-tiles`**, **Minisign/Ed25519**, or **BLAKE3/`bao-tree`** verified streaming.
4. **Terminal & Plugin Attack Surface**: Always enforce `age >= v1.4.0` (and patched `rage`) when decrypting untrusted files so plugin name sanitization, bounded armor line buffering, terminal control-character stripping, and binary-to-TTY refusal are active.

---

## 5. Concrete Relevance to `id`, `fleet`, `launchpad`, and Nix

1. **Nix / Homelab (`fleet`, `agenix`, `sops-nix`)**:
   - Audit existing `.age` secrets with `age-inspect --json` to inventory classical `X25519` / `ssh-ed25519` stanzas.
   - Plan a staged rollout: upgrade all host decryptors (`age >= 1.4.0` + updated hardware plugins) first, then rotate KEKs/identities to `age1pq1...` (and `age1tagpq1...` for YubiKey/TPM) and re-encrypt long-lived secrets in one atomic sweep to respect `RecipientWithLabels`.
2. **Local-First Encrypted Archives (`id` & `launchpad`)**:
   - Use **`DecryptReaderAt`** + **detached headers** as a blueprint for random-access encrypted bundle storage on Cloudflare R2 or Iroh blobs: store the ~1.6 KB `mlkem768x25519` header alongside chunked payload objects, unwrap the file key on the client (or via WebAuthn Level 3 PRF-wrapped identity), and range-read encrypted zip/SQLite pages without full-file downloads.
3. **Consistent PQ Primitives Across the Stack**:
   - `age v1.4.0`'s `mlkem768x25519` aligns directly with our broader 2026 PQ posture—**X-Wing / `ML-KEM-768 + X25519`** in HPKE, **TLS `X25519MLKEM768`** in `rustls`, and **Rosenpass** PQ PSK rotation on `fleet` WireGuard links.
