# Research Supplement: RFC 9155 -- Deprecating MD5 and SHA-1 Signature Hashes in TLS 1.2 and DTLS 1.2

- Track: Track B (`B508-B510`)
- Batch: `21513-b383`
- Primary Source: L. Velvindron, K. Moriarty, and A. Ghedini, _Deprecating MD5 and SHA-1 Signature Hashes in TLS 1.2 and DTLS 1.2_, IETF RFC 9155 (Proposed Standard, December 2021; updates RFC 5246).
- Reference URL: https://www.rfc-editor.org/info/rfc9155/

## 1. Scope and Cryptographic Motivation

RFC 5246 originally allowed MD5 and SHA-1 for digital signature hashing in TLS 1.2 and DTLS 1.2 handshakes. Practical collision attacks against MD5 (documented in RFC 6151) and SHA-1 (including transcript collision attacks and the 2017 practical SHA-1 collision demonstration) rendered both hash functions unsafe for handshake digital signatures.

RFC 9155 updates RFC 5246 to formally deprecate MD5 and SHA-1 for digital signatures in TLS 1.2 and DTLS 1.2. Crucially, RFC 9155 **does not** deprecate SHA-1 when used with HMAC for record-layer protection, as HMAC-SHA1 does not rely on collision resistance in the same way as handshake signatures.

## 2. Normative Protocol Requirements

RFC 9155 enforces the deprecation across four handshake messages and extensions:

1. **`signature_algorithms` Extension (Section 2)**: Clients `MUST` include the `signature_algorithms` extension in ClientHello and `MUST NOT` include MD5 or SHA-1 in it.
2. **`CertificateRequest` (Section 3)**: Servers `SHOULD NOT` advertise MD5 or SHA-1 in `CertificateRequest` messages.
3. **`ServerKeyExchange` (Section 4)**: Servers `MUST NOT` use MD5 or SHA-1 in `ServerKeyExchange` messages. If a client receives a `ServerKeyExchange` indicating MD5 or SHA-1, it `MUST` abort the connection with an `illegal_parameter` alert.
4. **`CertificateVerify` (Section 5)**: Clients `MUST NOT` use MD5 or SHA-1 in `CertificateVerify` messages. If a server receives a `CertificateVerify` with MD5 or SHA-1, it `MUST` abort the connection with an `illegal_parameter` alert.

## 3. IANA Registry Updates and Operational Impact

- **TLS SignatureScheme Registry**: RFC 9155 updates the recommended status of `rsa_pkcs1_sha1` (`0x0201`) and `ecdsa_sha1` (`0x0203`) to `N` (not recommended) per RFC 8447, and adds RFC 9155 as a reference on the `TLS SignatureAlgorithm` and `TLS HashAlgorithm` registries alongside RFCs 5246 and 8447.
- **Fallback Prevention**: Requiring clients to always send `signature_algorithms` without MD5/SHA-1 and requiring peers to abort with `illegal_parameter` prevents downgrade/fallback paths to weak signature hashes during TLS 1.2/DTLS 1.2 negotiation.
- Primary Source: L. Velvindron, K. Moriarty, and A. Ghedini, *Deprecating MD5 and SHA-1 Signature Hashes in TLS 1.2 and DTLS 1.2*, IETF RFC 9155 (Proposed Standard, December 2021; updates RFC 5246).
