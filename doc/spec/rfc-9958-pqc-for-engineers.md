# RFC 9958: Post-Quantum Cryptography for Engineers

## Document Metadata

- **RFC Number:** 9958
- **Title:** Post-Quantum Cryptography for Engineers
- **Category:** Informational (IETF Stream)
- **Working Group / Area:** Post-Quantum Use In Protocols (PQUIP) / Security Area (SEC)
- **Published:** June 2026
- **Authors:** A. Banerjee (Nokia), T. Reddy.K (Nokia), D. Schoinianakis (Nokia), T. Hollebeek (DigiCert), M. Ounsworth (Entrust Limited)
- **DOI:** `10.17487/RFC9958`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9958/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Threat Model (Sections 1, 3, 4)

RFC 9958 is an engineering guide to transitioning protocols, libraries, and infrastructure to **Post-Quantum Cryptography (PQC)** ahead of a Cryptographically Relevant Quantum Computer (CRQC). Unlike routine algorithm swaps, PQC migration often requires protocol redesign because PQC primitives have substantially larger keys, ciphertexts, and signatures, and expose KEM semantics rather than drop-in Diffie-Hellman or RSA encryption APIs.

### Asymmetric vs. Symmetric Quantum Impact

- **Asymmetric Cryptography (Critical Threat -- Shor's Algorithm):** Integer factorization (RSA) and discrete logarithms (FFDH, ECDH, ECDSA, Schnorr, BBS) are broken in polynomial time by a CRQC; simply increasing key size is infeasible. Full algorithm replacement is required.
- **Symmetric Cryptography & Hashes (Low Practical Risk -- Grover's Algorithm):** Grover's search gives a theoretical quadratic speedup (`2^128 -> 2^64`), but quantum operations are strictly serial and poorly parallelizable (`2^c` quantum computers reduce runtime only by `2^(c/2)`). Expert consensus considers **AES-128** practically quantum-safe, though compliance profiles such as NSA CNSA 2.0 and ANSSI recommend **AES-256**.

## 2. Standardized & Candidate PQC Algorithms (Sections 5, 6, 8)

### NIST Standardized & Selected Algorithms

- **KEMs:** **ML-KEM** (FIPS 203, module-lattice MLWE, IND-CCA2) and **HQC** (code-based RMRS syndrome decoding; selected, pending FIPS).
- **Stateless Signatures:** **ML-DSA** (FIPS 204, module-lattice Fiat-Shamir with Aborts, uniform integer sampling), **SLH-DSA** (FIPS 205, stateless hash-based HORST/SPHINCS+, up to `2^64` signatures), and **FN-DSA** (assigned FIPS 206, NTRU lattice GPV hash-and-sign; compact bandwidth but requires constant-time 64-bit floating-point Gaussian sampling).
- **Stateful Hash-Based Signatures (Section 10.3):** **XMSS** (RFC 8391) and **HSS/LMS** (RFC 8554) rely solely on hash security but require strict private-key state tracking (reuse breaks security); suited only to bounded, non-horizontally-scaled use cases such as firmware signing or secure boot.
- **ISO KEM Candidates (Section 6.1):** FrodoKEM (unstructured lattices), Classic McEliece (Goppa codes), and NTRU (including `sntrup761` used in SSH RFC 9941).

## 3. Security Levels and Key / Artifact Sizes (Sections 11, 12)

| Algorithm                      | PQ Level    | Public Key (B) | Private Key (B) | Ciphertext / Sig (B) |
| ------------------------------ | ----------- | -------------- | --------------- | -------------------- |
| `X25519` (Traditional KEM)     | --          | 32             | 32              | 32                   |
| `ECDSA-P256` (Traditional Sig) | --          | 64             | 32              | 64                   |
| `RSA-2048` (Traditional Sig)   | --          | 256            | 256             | 256                  |
| `ML-KEM-512`                   | 1 (AES-128) | 800            | 1,632           | 768                  |
| `ML-KEM-768`                   | 3 (AES-192) | 1,184          | 2,400           | 1,088                |
| `ML-KEM-1024`                  | 5 (AES-256) | 1,568          | 3,168           | 1,568                |
| `ML-DSA-44`                    | 2 (SHA-256) | 1,312          | 2,560           | 2,420                |
| `ML-DSA-65`                    | 3 (AES-192) | 1,952          | 4,032           | 3,309                |
| `ML-DSA-87`                    | 5 (AES-256) | 2,592          | 4,896           | 4,627                |
| `FN-DSA-512`                   | 1 (AES-128) | 897            | 1,281           | 666                  |
| `FN-DSA-1024`                  | 5 (AES-256) | 1,793          | 2,305           | 1,280                |
| `SLH-DSA-128s / 128f`          | 1 (AES-128) | 32             | 64              | 7,856 / 17,088       |
| `SLH-DSA-192s / 192f`          | 3 (AES-192) | 48             | 96              | 16,224 / 35,664      |
| `SLH-DSA-256s / 256f`          | 5 (AES-256) | 64             | 128             | 29,792 / 49,856      |

## 4. Protocol Engineering Implications (Sections 7, 9, 10, 12, 14)

- **Mosca Transition Model (`x + y > z`, Section 7):** Confidentiality is immediately exposed to **harvest-now, decrypt-later (HNDL)** attacks; deploy PQ/T hybrid key exchange first (self-contained in crypto libraries), while planning multi-year PKI/HSM/TPM hardware transitions for signatures.
- **KEM API & AKE vs. NIKE Trade-Off (Section 9):** KEMs expose `kemKeyGen() -> (pk, sk)`, `kemEncaps(pk) -> (ss, ct)`, `kemDecaps(ct, sk) -> ss`. Because `kemEncaps` is randomized, a KEM-based protocol can be either an **AKE** or a **NIKE**, but **not both simultaneously** without an extra round trip. Always feed KEM shared secrets through a KDF with context/public-key/ciphertext **binding** (Section 9.2.2) rather than using raw `ss` directly; note that ML-KEM lacks DH-style static-ephemeral authenticated HPKE modes (Section 9.3).
- **Pure vs. Pre-Hash Signatures (Section 10.4):** ML-DSA, FN-DSA, and SLH-DSA internally bind key material into message hashing (EUF-CMA and SUF-CMA secure). Prefer **pure mode** over external pre-hashing when bandwidth/HSM limits permit, because external pre-hashing reintroduces hash-collision forgery exposure.
- **Fragmentation & Lossy Networks (Sections 12, 14):** Larger keys/signatures span multiple packets (e.g., IKEv2 required Intermediate Exchange RFC 9242 / RFC 9370 for fragmentation) and raise latency/energy cost on constrained IoT devices.

## 5. PQ/T Hybrid Schemes & Security Best Practices (Sections 13, 15)

- **Hybrid Confidentiality & Authentication:** Combine a traditional algorithm with a PQC algorithm in explicit `"known good"` composite pairs (concatenated as in TLS 1.3 RFC 9954 or cascaded as in IKEv2 RFC 9370).
- **Strict Key Separation (Section 13.3.3):** **Never** reuse a component key from a single-algorithm certificate inside a hybrid key pair -- doing so enables stripping and cross-protocol attacks (see RFC 9955).
- **Cryptographic Agility & Side Channels (Sections 15.1, 15.2):** Maintain an inventory of hard-coded algorithms, enforce dynamic policy configuration, and guard lattice implementations against power/timing side-channel attacks (especially constant-time floating-point in FN-DSA).
- **No IANA Actions (Section 16).**

## 6. Implementation Checklist

- [ ] Inventory all asymmetric key-exchange and signing sites; eliminate hard-coded algorithm IDs.
- [ ] Prioritize PQ/T hybrid KEM rollout (e.g., X25519 + ML-KEM-768) for HNDL-sensitive confidentiality paths.
- [ ] Pass every KEM shared secret through a domain- and context-bound KDF (ciphertext + pk + transcript binding).
- [ ] Enforce strict key separation between standalone and hybrid signing keys; prefer pure-mode ML-DSA where streaming allows.

## 7. References

- NIST FIPS 203 (ML-KEM), FIPS 204 (ML-DSA), FIPS 205 (SLH-DSA)
- RFC 8391 (XMSS), RFC 8554 (HSS/LMS), RFC 9180 (HPKE), RFC 9242 / RFC 9370 (IKEv2 PQC)
- RFC 9794 (PQ/T Hybrid Terminology), RFC 9941 (SSH `sntrup761x25519-sha512`)
- RFC 9954 (Hybrid Key Exchange in TLS 1.3), RFC 9955 (Hybrid Signature Spectrums)
