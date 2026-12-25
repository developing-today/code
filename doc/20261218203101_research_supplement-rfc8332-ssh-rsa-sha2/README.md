# Research Supplement: RFC 8332 -- Use of RSA Keys with SHA-256 and SHA-512 in SSH

- **Batch**: `21513-b363` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B481`-`B483`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: D. Bider, _Use of RSA Keys with SHA-256 and SHA-512 in the Secure Shell (SSH) Protocol_, RFC 8332 -- https://www.rfc-editor.org/rfc/rfc8332.html

## 1. Public Key Format vs. Signature Algorithm Decoupling (B481)

In RFC 4253, the SSH public key algorithm name `ssh-rsa` coupled both the RSA public key wire encoding (`"ssh-rsa"`, `mpint e`, `mpint n`) and the RSASSA-PKCS1-v1_5 signature hash (SHA-1). As SHA-1 collision attacks advanced, SSH needed SHA-256 and SHA-512 signatures **without requiring users and hosts to re-encode existing `ssh-rsa` keys or `~/.ssh/authorized_keys` entries**:

- **Two New Signature Algorithm Names**:
  - `rsa-sha2-256` -- RSASSA-PKCS1-v1_5 using SHA-256.
  - `rsa-sha2-512` -- RSASSA-PKCS1-v1_5 using SHA-512.
- **Unchanged Public Key Blob Format**: Both `rsa-sha2-256` and `rsa-sha2-512` reuse the exact `"ssh-rsa"` public key blob format (`string "ssh-rsa"`, `mpint e`, `mpint n`).
- **Signature Blob Encoding**: The signature blob uses the negotiated signature algorithm name (`string "rsa-sha2-256"` or `string "rsa-sha2-512"`, followed by `string rsa_signature_blob`), rather than `"ssh-rsa"`.

## 2. Host Key Negotiation, `server-sig-algs`, and Agent Compatibility (B482)

- **Server Host Key Authentication (`SSH_MSG_KEXINIT`)**: Clients and servers advertise `rsa-sha2-256` and `rsa-sha2-512` in `server_host_key_algorithms` during key exchange. When negotiated, the server signs the exchange hash `H` with the corresponding SHA-2 hash while transmitting its existing `"ssh-rsa"` host public key blob.
- **Client `publickey` Authentication (`SSH_MSG_USERAUTH_REQUEST`)**:
  - The client sets the public key algorithm name field in `SSH_MSG_USERAUTH_REQUEST` (and the signature blob algorithm name) to `rsa-sha2-256` or `rsa-sha2-512`, while keeping `"ssh-rsa"` inside the embedded public key blob.
  - Because `SSH_MSG_KEXINIT` does not negotiate client userauth signature algorithms, servers advertise support via the RFC 8308 `server-sig-algs` extension in `SSH_MSG_EXT_INFO`.
- **Minimum Key Size**: RFC 8332 requires RSA keys used with `rsa-sha2-256` or `rsa-sha2-512` to be at least 2048 bits (implementations MAY reject smaller keys).

## 3. Spec-Gen Invariants and Test Targets (B483)

- **SSH RSA-SHA2 Interoperability Test Targets**:
  1. Verify a `publickey` auth request with algorithm `"rsa-sha2-256"` carrying an `"ssh-rsa"` key blob and an `"rsa-sha2-256"` signature blob authenticates successfully against an existing `ssh-rsa` entry in `authorized_keys`.
  2. Verify mismatching the algorithm name in `SSH_MSG_USERAUTH_REQUEST` (`"rsa-sha2-256"`) against the signature blob algorithm (`"ssh-rsa"` or `"rsa-sha2-512"`) is rejected.
  3. Verify a server advertising `server-sig-algs` containing `rsa-sha2-256,rsa-sha2-512` without `ssh-rsa` rejects legacy SHA-1 `ssh-rsa` signatures while accepting SHA-2 signatures from the same RSA key.
  4. Verify an SSH agent receiving the RFC 8332 / RFC 9987 RSA-SHA2 sign flags for an `ssh-rsa` key produces a signature blob tagged `"rsa-sha2-256"` or `"rsa-sha2-512"` accordingly.
- **Primary Source**: D. Bider, *Use of RSA Keys with SHA-256 and SHA-512 in the Secure Shell (SSH) Protocol*, RFC 8332 -- https://www.rfc-editor.org/rfc/rfc8332.html
