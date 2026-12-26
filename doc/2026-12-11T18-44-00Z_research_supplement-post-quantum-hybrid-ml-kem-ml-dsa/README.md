# Research Supplement: Post-Quantum Hybrid Key Exchange and Signatures (ML-KEM / ML-DSA) (Track E: E34-E36)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track E (E34 NIST FIPS 203 ML-KEM and FIPS 204 ML-DSA standards, E35 hybrid X25519MLKEM768 key exchange in TLS 1.3 and rustls, E36 post-quantum wire-size budgets for QUIC handshakes, MLS, and signed journals)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Encrypted traffic and long-lived archives recorded today face "harvest now, decrypt later" (HNDL) risk from future cryptanalytically relevant quantum computers, while post-quantum primitives carry significantly larger keys and signatures than Curve25519:

1. What security levels and byte sizes define NIST FIPS 203 (ML-KEM) and FIPS 204 (ML-DSA)?
2. Why is hybrid key exchange (`X25519MLKEM768`) urgent for confidentiality today, whereas post-quantum authentication signatures can migrate on a more measured schedule?
3. How do kilobyte-scale PQ ciphertexts and signatures affect QUIC initial-packet budgets, MLS group commits, and per-entry signed journals in ID?

## 2. Primary Source Findings

### 2.1 NIST FIPS 203 (ML-KEM) and FIPS 204 (ML-DSA) (E34)

NIST finalized ML-KEM (Module-Lattice-Based Key-Encapsulation Mechanism, derived from CRYSTALS-Kyber) as FIPS 203 and ML-DSA (Module-Lattice-Based Digital Signature Algorithm, derived from CRYSTALS-Dilithium) as FIPS 204 (see [NIST FIPS 203: ML-KEM](https://csrc.nist.gov/pubs/fips/203/final) and [NIST FIPS 204: ML-DSA](https://csrc.nist.gov/pubs/fips/204/final)).

- **Concrete size jump**: ML-KEM-768 has a 1,184-byte encapsulation key and 1,088-byte ciphertext (vs. 32 bytes for X25519). ML-DSA-65 has a 1,952-byte public key and 3,309-byte signature (vs. 32 bytes / 64 bytes for Ed25519).
- **RustCrypto availability**: Pure-Rust implementations such as the `ml-kem` crate provide `no_std`-compatible FIPS 203 primitives suitable for embedding across ID's Rust targets (see [ml-kem Crate Documentation](https://docs.rs/ml-kem/latest/ml_kem/)).

### 2.2 Hybrid `X25519MLKEM768` in TLS 1.3 and `rustls` (E35)

Hybrid key exchange combines a classical ECDH shared secret (X25519) with a post-quantum KEM shared secret (ML-KEM-768) so the session remains secure as long as _either_ primitive holds (see [IETF TLS ECDHE-MLKEM Draft](https://datatracker.ietf.org/doc/html/draft-ietf-tls-ecdhe-mlkem) and [rustls/rustls Repository](https://github.com/rustls/rustls)).

- **Urgency asymmetry**: Confidentiality (key exchange) is vulnerable retroactively to recorded traffic (HNDL), making hybrid `X25519MLKEM768` high priority right now. Authentication signatures (Ed25519) cannot be forged retroactively in the past, so signature migration requires crypto agility first rather than bloating every tiny journal entry immediately.

### 2.3 Wire-Budget and Protocol Agility Impacts (E36)

- **QUIC handshake amplification**: A 1,184-byte `X25519MLKEM768` ClientHello key share spans two UDP datagrams instead of one; QUIC endpoints must ensure initial-packet coalescing and anti-amplification limits accommodate multi-packet ClientHellos cleanly.
- **Journal signature amortization**: Signing every 100-byte journal mutation individually with a 3.3 KiB ML-DSA signature would multiply storage by >30x; batching entries under a Merkle tree root and signing the root hash amortizes PQ signature size cleanly when ML-DSA is enabled.

## 3. Comparative Summary

| Primitive                     | Public Key | Ciphertext / Sig | HNDL Urgency                   | Migration Strategy in ID                                  |
| ----------------------------- | ---------- | ---------------- | ------------------------------ | --------------------------------------------------------- |
| X25519 / Ed25519              | 32 B       | 32 B / 64 B      | Vulnerable to future CRQC      | Classical baseline                                        |
| `X25519MLKEM768` (Hybrid KEM) | 1,216 B    | 1,120 B          | High (adopt early)             | Default transport & MLS KEM via `rustls` / PQ ciphersuite |
| ML-DSA-65 (FIPS 204)          | 1,952 B    | 3,309 B          | Lower (no retroactive forgery) | Crypto-agile algorithm IDs + Merkle-batched roots         |

## 4. Design Takeaways for ID

1. **Enable hybrid `X25519MLKEM768` on transport links first**: Adopt `rustls` hybrid post-quantum key exchange for QUIC/TLS connections so recorded peer and relay traffic is protected against harvest-now-decrypt-later attacks immediately.
2. **Version all key and signature envelopes explicitly**: Tag every public key, capability token, and journal signature with an explicit algorithm suite ID so ID can add hybrid Ed25519+ML-DSA suites without breaking existing data.
3. **Sign Merkle batch roots rather than individual tiny deltas**: Amortizing signatures over Merkle batches keeps journal overhead low today and makes future 3.3 KiB ML-DSA signatures practically free.

## 5. References

1. [NIST FIPS 203: Module-Lattice-Based Key-Encapsulation Mechanism Standard (ML-KEM)](https://csrc.nist.gov/pubs/fips/203/final)
2. [NIST FIPS 204: Module-Lattice-Based Digital Signature Standard (ML-DSA)](https://csrc.nist.gov/pubs/fips/204/final)
3. [IETF Hybrid Key Exchange in TLS 1.3: ECDHE-MLKEM](https://datatracker.ietf.org/doc/html/draft-ietf-tls-ecdhe-mlkem)
4. [rustls/rustls Repository](https://github.com/rustls/rustls)
5. [ml-kem Crate Documentation](https://docs.rs/ml-kem/latest/ml_kem/)
   Hybrid key exchange combines a classical ECDH shared secret (X25519) with a post-quantum KEM shared secret (ML-KEM-768) so the session remains secure as long as _either_ primitive holds (see [IETF TLS ECDHE-MLKEM Draft](https://datatracker.ietf.org/doc/html/draft-ietf-tls-ecdhe-mlkem) and [rustls/rustls Repository](https://github.com/rustls/rustls)).
   | Primitive | Public Key | Ciphertext / Sig | HNDL Urgency | Migration Strategy in ID |
   | --- | --- | --- | --- | --- |
   | X25519 / Ed25519 | 32 B | 32 B / 64 B | Vulnerable to future CRQC | Classical baseline |
   | `X25519MLKEM768` (Hybrid KEM) | 1,216 B | 1,120 B | High (adopt early) | Default transport & MLS KEM via `rustls` / PQ ciphersuite |
   | ML-DSA-65 (FIPS 204) | 1,952 B | 3,309 B | Lower (no retroactive forgery) | Crypto-agile algorithm IDs + Merkle-batched roots |
