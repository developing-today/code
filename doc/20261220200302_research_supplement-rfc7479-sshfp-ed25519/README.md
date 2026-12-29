# Research Supplement: RFC 7479 -- Using Ed25519 in SSHFP Resource Records

- **Track / Cells**: Track E (`E607-E609`)
- **Batch**: `21513-b458` (`code-producer-seat`)
- **Primary Source**: S. Moonesamy, "Using Ed25519 in SSHFP Resource Records", IETF RFC 7479 (Informational), March 2015, DOI `https://doi.org/10.17487/RFC7479` ([RFC Editor](https://www.rfc-editor.org/info/rfc7479/)) and companion SSH algorithm spec RFC 8709 ([RFC Editor](https://www.rfc-editor.org/info/rfc8709/))
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and IANA Registry Update

RFC 4255 defined the DNS `SSHFP` (SSH Fingerprint) resource record so SSH clients can verify a remote host's public key fingerprint via DNSSEC rather than relying purely on trust-on-first-use (TOFU). When OpenSSH and other implementations adopted the Ed25519 signature algorithm (later formalized for SSH in RFC 8709 as `ssh-ed25519`), an `SSHFP` public-key algorithm code point was needed.

RFC 7479 updates the IANA **"SSHFP RR Types for public key algorithms"** registry by allocating algorithm number **4** for **Ed25519**.

## 2. Wire Format and SHA-256 Fingerprint Computation

An `SSHFP` RDATA record consists of three fields: `(algorithm, fptype, fingerprint)`:

- **`algorithm`**: `4` (Ed25519, allocated by RFC 7479).
- **`fptype`**: `2` (SHA-256, as defined in FIPS 180-4 / RFC 6594; RFC 7479 specifies Ed25519 public keys with SHA-256 fingerprints rather than legacy SHA-1).
- **`fingerprint`**: The SHA-256 digest of the wire-encoded SSH public key blob (`string "ssh-ed25519"` followed by the 32-octet Ed25519 public key as formalized in RFC 8709 Section 4).

## 3. Security Considerations and DNSSEC Dependency

- **DNSSEC requirement**: As with RFC 4255, `SSHFP` records only provide cryptographic host-key authentication when validated with DNSSEC. Unsigned DNS responses carrying `SSHFP` records are vulnerable to on-path spoofing and must not be trusted blindly by SSH clients.
- **Algorithm strength**: Pairing Ed25519 (`algorithm = 4`) with SHA-256 (`fptype = 2`) avoids both legacy RSA/DSA key-size trade-offs and SHA-1 collision weaknesses in SSH host-key verification.

## 4. Verification Checklist for Integrator Review

- Verify that `https://www.rfc-editor.org/info/rfc7479/` resolves to RFC 7479 (S. Moonesamy, March 2015, Informational).
- Confirm the IANA `SSHFP` algorithm allocation for Ed25519, SHA-256 fingerprint pairing, and DNSSEC dependency against RFC 7479 and RFC 8709 Section 8.
