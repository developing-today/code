# RFC 10042: Post-Quantum/Traditional Hybrid Key Exchange with ML-KEM for SSH

## Metadata

- **Document:** RFC 10042
- **Title:** Post-Quantum/Traditional Hybrid Key Exchange with the Module-Lattice-Based Key-Encapsulation Mechanism for Use in SSH
- **Status:** Informational (IETF Stream, IESG-Approved)
- **Published:** August 2026
- **DOI:** `10.17487/RFC10042`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10042/
- **Authors:** P. Kampanakis (AWS), D. Stebila (University of Waterloo), T. Hansen (AWS)
- **Key Normative References:** FIPS 203 (ML-KEM), RFC 4251, RFC 4253, RFC 5656, RFC 6234, RFC 8731

## 1. Scope and Security Motivation

RFC 10042 extends the Secure Shell (SSH) transport layer key exchange (RFC 4253 Section 7) with three Post-Quantum/Traditional (PQ/T) Hybrid key exchange methods combining NIST FIPS 203 **ML-KEM** (Module-Lattice-Based Key-Encapsulation Mechanism) with classical Elliptic-Curve Diffie-Hellman (ECDH / X25519). This mitigates "harvest now, decrypt later" adversaries (RFC 9958) while retaining classical security if either primitive is later weakened. Its message abstraction and exchange hash layout align with RFC 9941 (`sntrup761x25519-sha512`).

## 2. Registered Key Exchange Methods (IANA)

IANA registered three methods in the SSH **Key Exchange Method Names** registry, all with `OK to Implement: SHOULD`:

| Method Name                | Post-Quantum KEM       | Traditional ECDH                           | `K_CL` Byte Array Size | Hash (`HASH`) |
| -------------------------- | ---------------------- | ------------------------------------------ | ---------------------- | ------------- |
| `mlkem768nistp256-sha256`  | ML-KEM-768 (FIPS 203)  | NIST P-256 (`secp256r1`, RFC 5656)         | 32 bytes               | SHA-256       |
| `mlkem1024nistp384-sha384` | ML-KEM-1024 (FIPS 203) | NIST P-384 (`secp384r1`, RFC 5656)         | 48 bytes               | SHA-384       |
| `mlkem768x25519-sha256`    | ML-KEM-768 (FIPS 203)  | Curve25519 (`X25519`, RFC 7748 / RFC 8731) | 32 bytes               | SHA-256       |

## 3. Protocol Messages and Validation Rules

RFC 10042 defines two method-specific SSH message numbers (RFC 4250 range 30-49):

- `SSH_MSG_KEX_HYBRID_INIT = 30` (Client -> Server):
  - `byte SSH_MSG_KEX_HYBRID_INIT`
  - `string C_INIT` where `C_INIT = C_PK2 || C_PK1` (`C_PK2` = ML-KEM public key from `KeyGen()`; `C_PK1` = ephemeral classical ECDH/X25519 public key).
- `SSH_MSG_KEX_HYBRID_REPLY = 31` (Server -> Client):
  - `byte SSH_MSG_KEX_HYBRID_REPLY`
  - `string K_S` (server public host key)
  - `string S_REPLY` where `S_REPLY = S_CT2 || S_PK1` (`S_CT2` = ML-KEM ciphertext from `Encaps(C_PK2)`; `S_PK1` = ephemeral classical server public key)
  - `string signature` (host key signature over exchange hash `H`).

### 3.1 Mandatory Length and Key Validation

1. **Server Checks on `C_INIT`:** Before encapsulating `S_CT2`, the server MUST verify `len(C_INIT) == expected_len(C_PK2) + expected_len(C_PK1)` (preventing length-extension attacks), perform the **FIPS 203 Section 7.2 encapsulation key checks** on `C_PK2`, and validate `C_PK1` per RFC 5656 Section 4 or RFC 8731 Section 3.
2. **Client Checks on `S_REPLY`:** Before decapsulating `S_CT2`, the client MUST verify `len(S_REPLY) == expected_len(S_CT2) + expected_len(S_PK1)`, validate `S_PK1` per RFC 5656/8731, and decapsulate `K_PQ = Decaps(sk, S_CT2)`.
3. **Failure Action:** On any length check, key check, or decapsulation failure, the peer MUST abort with `SSH_MSG_DISCONNECT` and reason code `SSH_DISCONNECT_KEY_EXCHANGE_FAILED`.

## 4. Shared Secret Combiner and Key Derivation

- **Fixed-Length Secret Encoding (Side-Channel Mitigation):** Unlike legacy RFC 4253/5656/8731 `mpint` encoding (which leaked leading zero bytes via timing, akin to Raccoon/Lucky13), BOTH `K_PQ` and `K_CL` MUST be encoded as **fixed-length big-endian byte arrays** (`32` bytes for X25519/P-256; `48` bytes for P-384).
- **Shared Secret `K`:**
  `K = HASH(K_PQ || K_CL)`
- **Exchange Hash `H`:** Computed as `HASH` over the SSH-string concatenation:
  `V_C || V_S || I_C || I_S || K_S || C_INIT || S_REPLY || string(K)`
  Critically, `K` is encoded as an SSH **`string`** (RFC 4251 Section 5), NOT as an `mpint`, both in `H` and in subsequent RFC 4253 Section 7.2 symmetric key derivation.
- **Packet Size:** All three methods fit well within RFC 4253's minimum required 32,768-byte payload / 35,000-byte total packet limits.

## 5. Security and Implementation Considerations

- **Fresh Ephemerals & Randomness:** Implementations MUST generate fresh ephemeral ECDH and ML-KEM keypairs per connection and MUST NOT reuse randomness during ML-KEM encapsulation (FIPS 203 Section 3.3).
- **Curve Guidance:** `mlkem768x25519-sha256` is generally easier to implement in constant time and faster than NIST curves; `mlkem768nistp256-sha256` and `mlkem1024nistp384-sha384` support regulatory/FIPS compliance (Appendix B notes alignment with NIST SP 800-135 / SP 800-227).

## 6. Conformance Checklist

- [ ] Negotiate `mlkem768x25519-sha256`, `mlkem768nistp256-sha256`, and/or `mlkem1024nistp384-sha384` in `SSH_MSG_KEXINIT` using message numbers `30` and `31`.
- [ ] Enforce exact `C_INIT` / `S_REPLY` byte lengths and FIPS 203 Section 7.2 encapsulation key validation, disconnecting with `SSH_DISCONNECT_KEY_EXCHANGE_FAILED` on error.
- [ ] Encode `K_PQ` and `K_CL` as fixed-length big-endian byte arrays, compute `K = HASH(K_PQ || K_CL)`, and encode `K` as an SSH `string` (not `mpint`) in `H` and RFC 4253 key derivation.
- [ ] Generate strictly ephemeral ML-KEM and ECDH keys per connection with fresh CSPRNG entropy.
