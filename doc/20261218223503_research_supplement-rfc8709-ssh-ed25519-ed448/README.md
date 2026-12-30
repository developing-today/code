# Research Supplement: RFC 8709 -- Ed25519 and Ed448 Public Key Algorithms for SSH

- **Batch**: `21513-b367` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B487`-`B489`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: B. Harris and L. Velvindron, _Ed25519 and Ed448 Public Key Algorithms for the Secure Shell (SSH) Protocol_, RFC 8709 (February 2020; updates RFC 4253) -- https://www.rfc-editor.org/info/rfc8709/

## 1. Algorithm Identifiers and Wire Encodings (B487)

RFC 8709 formalizes the `"ssh-ed25519"` and `"ssh-ed448"` digital signature public key algorithms for SSH host authentication and `publickey` user authentication (signing only; encryption is not supported):

- **Public Key Wire Format** (RFC 4251 `string` = `uint32` big-endian length + bytes):
  - `ssh-ed25519`: `string "ssh-ed25519"` + `string key` (exact **32 octets** per RFC 8032 Section 5.1.5).
  - `ssh-ed448`: `string "ssh-ed448"` + `string key` (exact **57 octets** per RFC 8032 Section 5.2.5).
- **Signature Wire Format**:
  - `ssh-ed25519`: `string "ssh-ed25519"` + `string signature` (exact **64 octets** per RFC 8032 Section 5.1.6).
  - `ssh-ed448`: `string "ssh-ed448"` + `string signature` (exact **114 octets** per RFC 8032 Section 5.2.6).

## 2. Verification Semantics and DNS SSHFP Integration (B488)

- **Deterministic EdDSA Verification**:
  - `ssh-ed25519` uses PureEdDSA (`Ed25519`, RFC 8032 Section 5.1.7) and `ssh-ed448` uses PureEdDSA (`Ed448` with empty context, RFC 8032 Section 5.2.7). Deterministic nonce derivation eliminates the per-signature RNG catastrophic failure mode of ECDSA.
- **DNS `SSHFP` Resource Record Types**:
  - `ssh-ed25519` uses `SSHFP` algorithm type `4` (defined in RFC 7479).
  - `ssh-ed448` registers `SSHFP` algorithm type `6` in IANA (RFC 8709 Sections 8-9), paired with fingerprint type `2` (SHA-256) over the complete SSH public key blob.

## 3. Spec-Gen Invariants and Test Targets (B489)

- **SSH EdDSA Codec & Verifier Test Targets**:
  1. Verify key-blob parser rejects `ssh-ed25519` keys with length `!= 32` octets and `ssh-ed448` keys with length `!= 57` octets, as well as trailing garbage bytes.
  2. Verify signature parser rejects `ssh-ed25519` signatures with length `!= 64` octets and `ssh-ed448` signatures with length `!= 114` octets.
  3. Verify algorithm name mismatch between the outer SSH auth/hostkey request and the inner encoded blob string is rejected before calling EdDSA verification.
  4. Verify `SSHFP` fingerprint generation hashes the exact wire-encoded public key blob (`string alg + string key`) and emits algorithm code `4` for Ed25519 and `6` for Ed448.
- **Primary Source**: B. Harris and L. Velvindron, _Ed25519 and Ed448 Public Key Algorithms for the Secure Shell (SSH) Protocol_, RFC 8709 (February 2020; updates RFC 4253) -- https://www.rfc-editor.org/info/rfc8709/
