# Research Supplement: RFC 4255 -- DNS `SSHFP` Resource Records

- **Batch**: `21513-b356` (`code-producer-seat`)
- **Track / Cells**: Track B (`B472`-`B474`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: J. Schlyter and W. Griffin, _Using DNS to Securely Publish Secure Shell (SSH) Key Fingerprints_, RFC 4255 -- https://www.rfc-editor.org/rfc/rfc4255

## 1. `SSHFP` RRTYPE 44 Wire and Presentation Format (B472)

RFC 4255 defines the `SSHFP` DNS Resource Record (Type `44`, Class `IN`) so SSH clients can verify an unknown server's host public key fingerprint via DNS rather than relying solely on Trust-On-First-Use (TOFU) manual confirmation:

- **RDATA Wire Layout**:
  1. **`algorithm`** (1 octet, unsigned integer): Public key algorithm identifier (`1` = RSA, `2` = DSS/DSA in RFC 4255; later IANA registries added `3` = ECDSA in RFC 6594 and `4` = Ed25519 in RFC 7479).
  2. **`fp type`** (1 octet, unsigned integer): Fingerprint hash algorithm (`1` = SHA-1 in RFC 4255; later `2` = SHA-256 added in RFC 6594).
  3. **`fingerprint`** (variable length binary octets): Raw digest of the SSH public key blob (`SSH_MSG_KEX*` host key format as specified in RFC 4253 Section 6.6 -- e.g., 20 octets for SHA-1, 32 octets for SHA-256).
- **Presentation Format**: Two decimal integers followed by a hexadecimal string (whitespace permitted inside the hex string in zone files):
  ```text
  host.example.  SSHFP 1 1 123456789abcdef67890123456789abcdef67890
  ```

## 2. Trust Model and DNSSEC Dependency (B473)

RFC 4255 explicitly separates key-fingerprint distribution from transport integrity:

- **DNSSEC Requirement for Automated Trust**: An `SSHFP` record returned over unauthenticated DNS provides **no protection** against active on-path attackers (who can spoof both the SSH connection and the DNS `SSHFP` response). Clients MUST NOT automatically trust an `SSHFP` match unless the DNS response is cryptographically authenticated (via DNSSEC validation, e.g., `AD` bit from a trusted validating resolver or local DNSSEC validation).
- **Mismatch vs. Absence Behavior**:
  - **DNSSEC-validated match**: Client may accept the host key without prompting (or as configured by policy such as OpenSSH `VerifyHostKeyDNS yes`).
  - **DNSSEC-validated mismatch** (valid `SSHFP` RRset exists for the host, none match the presented key): Strong indicator of a MITM attack or stale DNS record; client should warn or abort rather than silently falling back to TOFU.
  - **Unauthenticated response** (`AD=0`): Client may at most display the DNS fingerprint as advisory information (OpenSSH `VerifyHostKeyDNS ask`) and MUST still require user verification or local `known_hosts`.

## 3. Spec-Gen Invariants and Test Targets (B474)

- **Key Blob Hashing Rule**: The fingerprint MUST be computed over the exact SSH wire-encoded public key blob (length-prefixed algorithm name + key parameters), NOT over the base64 `authorized_keys` text line.
- **DNS / SSH Verification Test Targets**:
  1. Verify `SSHFP` RDATA parser rejects records shorter than 3 octets (missing `algorithm`, `fp type`, or empty `fingerprint`) or with unknown/zero `algorithm` or `fp type`.
  2. Verify SHA-1 (`fp type = 1`) fingerprint length is 20 octets (40 hex chars) and matches `SHA-1(ssh_pubkey_wire_blob)`.
  3. Verify a DNSSEC-unvalidated (`AD=0`) `SSHFP` match NEVER auto-accepts an unknown host key without user confirmation.
  4. Verify a DNSSEC-validated (`AD=1`) `SSHFP` RRset containing a non-matching fingerprint triggers a mismatch error/warning instead of silent acceptance.
- **Primary Source**: J. Schlyter and W. Griffin, _Using DNS to Securely Publish Secure Shell (SSH) Key Fingerprints_, RFC 4255 -- https://www.rfc-editor.org/rfc/rfc4255
