# RFC 9500: Standard Public Key Cryptography (PKC) Test Keys

## Metadata

- **RFC:** 9500
- **Title:** Standard Public Key Cryptography (PKC) Test Keys
- **Published:** December 2023
- **Status:** Informational (Individual Submission in the IETF SEC Area)
- **Authors:** P. Gutmann (University of Auckland), C. Bonnell (DigiCert)
- **DOI:** `https://doi.org/10.17487/RFC9500`
- **Canonical Reference:** `https://www.rfc-editor.org/info/rfc9500/`

## 1. Purpose and Scope

RFC 9500 defines a canonical catalog of publicly known Public Key Cryptography (PKC) test keys intended for software testing, protocol test vectors, and preconfigured sample credentials. Analogous to the **EICAR** antivirus test file and the **GTUBE** spam test string, publishing these keys in a standard RFC enables cryptographic libraries, certificate linters, static analyzers, and relying parties to recognize and flag them as **zero-security test keys** if they ever leak into production.

The specification covers three major asymmetric algorithm families (including legacy key sizes such as 1024-bit RSA/DLP to support testing of installed legacy codebases):

1. **RSA** (`testRSA1024`, `testRSA2048`, `testRSA4096`)
2. **DLP** -- Discrete Logarithm Problem algorithms such as DSA, Diffie-Hellman (DH), and Elgamal (`testDLP1024`, `testDLP2048`, `testDLP4096`)
3. **ECDLP** -- Elliptic Curve Discrete Logarithm Problem algorithms such as ECDSA and ECDH (`testECCP256`, `testECCP384`, `testECCP521`)

## 2. Representation Conventions (Section 2)

Every test key in RFC 9500 is published in two interoperable formats:

1. **C-Like Source-Code Array Format:** Directly embeddable in C, C++, Java, JavaScript, Go, Swift, and Rust. Each numeric key component is specified as:
   - A **bit length** (from which nominal key size is derived), followed by
   - A **big-endian byte array** (most significant byte first).
2. **OpenSSL PEM Encoded Private Key Format:**
   - RSA keys: `-----BEGIN RSA PRIVATE KEY-----` (PKCS#1 DER Base64)
   - DLP keys: `-----BEGIN DSA PRIVATE KEY-----` (OpenSSL DSA DER Base64)
   - ECDLP keys: `-----BEGIN EC PRIVATE KEY-----` (SEC1 / RFC 5915 DER Base64)

Each key also carries a standardized identifier name (`testRSA1024`, etc.) for consistent cross-implementation referencing.

## 3. Standard Test Key Inventory

### 3.1 RSA Keys (Section 2.1)

All three RSA test keys use public exponent `e = 65537` (`17` bits: `{ 0x01, 0x00, 0x01 }`) and include full CRT parameters (`n`, `e`, `d`, `p`, `q`, `u`, `exponent1`, `exponent2`):

| Standard Name | Nominal Size | `n` Prefix (MSB..LSB)                         | `d` Bits | `p` / `q` Bits |
| ------------- | ------------ | --------------------------------------------- | -------- | -------------- |
| `testRSA1024` | 1024-bit     | `0xB0, 0xD1, 0x83, 0x52 ... 0x8A, 0x62, 0x3F` | 1023     | 512 / 512      |
| `testRSA2048` | 2048-bit     | `0xB0, 0xF9, 0xE8, 0x19 ... 0x8F, 0x53, 0x13` | 2047     | 1024 / 1024    |
| `testRSA4096` | 4096-bit     | `0xB3, 0x8B, 0x49, 0x60 ... 0x7F, 0x20, 0xE5` | 4095     | 2048 / 2048    |

### 3.2 DLP Keys (Section 2.2)

Each DLP test key defines domain parameters `(p, q, g)`, private key `x`, and public key `y = g^x mod p`:

| Standard Name | Nominal Size | `p` Bits / Prefix                              | `q` Bits | `g` Bits | `x` Bits | `y` Bits |
| ------------- | ------------ | ---------------------------------------------- | -------- | -------- | -------- | -------- |
| `testDLP1024` | 1024-bit     | 1018 (`0x03, 0x0C, 0xDF, 0xC3 ... 0x7B, 0xB3`) | 160      | 1017     | 157      | 1018     |
| `testDLP2048` | 2048-bit     | 2042 (`0x03, 0x2D, 0xD5, 0x53 ... 0x19, 0x53`) | 225      | 2040     | 223      | 2042     |
| `testDLP4096` | 4096-bit     | 4086 (`0x31, 0xD2, 0x55, 0x5F ... 0x1A, 0x9B`) | 305      | 4085     | 305      | 4086     |

### 3.3 ECDLP Keys (Section 2.3)

Each NIST prime-curve test key defines uncompressed public key coordinates `(qx, qy)` and private scalar `d`:

| Standard Name | Curve                    | Field Bits | `qx` Prefix / Suffix                          | `d` Prefix / Suffix                           |
| ------------- | ------------------------ | ---------- | --------------------------------------------- | --------------------------------------------- |
| `testECCP256` | NIST P-256 (`secp256r1`) | 256        | `0x42, 0x25, 0x48, 0xF8 ... 0x45, 0xC5, 0xB1` | `0xE6, 0xCB, 0x5B, 0xDD ... 0xC6, 0x4F, 0xC1` |
| `testECCP384` | NIST P-384 (`secp384r1`) | 384        | `0x5B, 0x09, 0x01, 0xB8 ... 0x4C, 0x25, 0xDD` | `0xE2, 0x56, 0x33, 0x28 ... 0x35, 0x74, 0x9D` |
| `testECCP521` | NIST P-521 (`secp521r1`) | 521        | `0x01, 0xD0, 0xFD, 0x72 ... 0xE6, 0x18, 0xDB` | `0x01, 0xD9, 0x24, 0xDC ... 0x58, 0x02, 0xEA` |

## 4. Extensibility Guidelines (Section 1)

Future documents adding standard test keys for additional algorithm families (e.g., Ed25519/Ed448, X25519, or post-quantum algorithms such as ML-KEM / ML-DSA) should update RFC 9500 and preserve the same big-endian C-like byte-array notation, encoded key format, and standardized identifier naming convention.

## 5. IANA and Security Considerations (Sections 3 and 4)

- **IANA Considerations:** RFC 9500 requires **no IANA actions**.
- **Security Considerations:**
  - Every key in RFC 9500 is publicly known and provides **zero cryptographic security**.
  - These keys **MUST NEVER** be used or trusted in production environments (as Section 4 notes wryly, the authors "await the inevitable Common Vulnerabilities and Exposures (CVEs)").
  - Production CAs, TLS stacks, SSH servers, code-signing verifiers, and secret scanners SHOULD maintain a denylist of the SubjectPublicKeyInfo (SPKI) hashes / public moduli / curve points of all nine RFC 9500 test keys and reject or alert immediately if encountered outside test harnesses.

## 6. Verification Checklist

1. **Consistency Audit:** Verify that parsing each OpenSSL PEM block reproduces the exact big-endian integer components `(n, e, d, p, q, u, exponent1, exponent2)` for RSA, `(p, q, g, x, y)` for DLP, and `(qx, qy, d)` for ECDLP.
2. **Production Denylist Check:** Confirm certificate issuance linters and production key-import routines detect and reject all nine RFC 9500 public keys.
3. **Mathematical Validity:** Verify `n == p * q` for RSA keys, `y == pow(g, x, p)` for DLP keys, and `(qx, qy) == d * G` on the respective NIST curve for ECDLP keys.
