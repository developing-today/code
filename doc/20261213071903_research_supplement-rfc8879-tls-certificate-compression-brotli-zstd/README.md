# Research Supplement: TLS Certificate Compression (`RFC 8879`) -- `compress_certificate`, `brotli`/`zstd` & Decompression Limits

- **Batch**: `21513-b99` (`code-producer-seat`)
- **Track / Cells**: Track B (`B130`-`B132`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 8879: TLS Certificate Compression](https://www.rfc-editor.org/info/rfc8879/) (December 2020, A. Ghedini & V. Vasiliev) and its IANA extension registration details in [draft-ietf-tls-certificate-compression](https://datatracker.ietf.org/doc/html/draft-ietf-tls-certificate-compression-05). Because X.509 certificate chains often dominate TLS 1.3 handshake byte budgets (triggering extra TCP/QUIC congestion-window round trips), RFC 8879 compresses the `Certificate` handshake message without re-introducing CRIME/BREACH record-layer compression risks.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Negotiation (`compress_certificate(27)`) & Algorithms

- **Extension Placement**: Sent in `ClientHello` (`CH`) and/or `CertificateRequest` (`CR`) in TLS 1.3 (`ExtensionType = 27`, IANA Recommended = `Yes`). The sender lists the algorithms it is willing to **decompress**:
  - `zlib(1)`
  - `brotli(2)` (RFC 7932)
  - `zstd(3)` (RFC 8478)
- **Wire Format (`CompressedCertificate`)**:
  - `CertificateCompressionAlgorithm algorithm`
  - `uint24 uncompressed_length`
  - `opaque compressed_certificate_message<1..2^24-1>`
- If `server_certificate_type` or `client_certificate_type` (RFC 7250) alters the `Certificate` format, the altered message is compressed instead.

### 2.2 Security & Decompression-Bomb Controls (Section 5)

- **Identical Post-Decompression Verification**: Once decompressed, the `Certificate` message **MUST** be parsed and verified identically to an uncompressed `Certificate` message.
- **Strict Output Size & Memory Bounds**: Implementations **SHOULD** bound decompression memory usage and **MUST** limit the decompressed output to the declared `uncompressed_length` (and to the TLS framing maximum of `16,777,216` bytes, or a stricter implementation-defined ceiling identical to the uncompressed limit), **aborting the connection** if decompression output exceeds that bound.
- **Traffic-Analysis Padding Interaction**: Because certificate compression changes encrypted `Certificate` message length in a content-dependent way, any TLS 1.3 record padding scheme (RFC 8446 Sections 5.4 / E.3) designed to hide certificate identity must explicitly account for compression or disable certificate compression.

## 3. Architecture & Security Guardrails

| Hazard                                                  | Root Cause                                                                                             | Guardrail                                                                                                                              |
| ------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------- |
| Memory exhaustion / decompression bomb on TLS handshake | Peer sends tiny compressed payload expanding past declared `uncompressed_length` or local max          | Enforce strict streaming decompression caps matching `min(uncompressed_length, max_cert_msg_bytes)` and abort immediately on overshoot |
| Handshake latency regression from large PQ/X.509 chains | Uncompressed certificate chains exceed initial congestion window (`IW10` / QUIC 3x anti-amplification) | Enable `brotli(2)` or `zstd(3)` via `compress_certificate` for TLS 1.3 endpoints serving multi-cert or post-quantum chains             |
| Certificate length fingerprinting                       | Padding policy assumes fixed uncompressed cert sizes while compression is active                       | Apply TLS 1.3 record padding _after_ compression or disable certificate compression where length hiding is required                    |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 8879: TLS Certificate Compression -- RFC Editor](https://www.rfc-editor.org/info/rfc8879/)
- [draft-ietf-tls-certificate-compression -- IETF Datatracker](https://datatracker.ietf.org/doc/html/draft-ietf-tls-certificate-compression-05)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Memory exhaustion / decompression bomb on TLS handshake | Peer sends tiny compressed payload expanding past declared `uncompressed_length` or local max | Enforce strict streaming decompression caps matching `min(uncompressed_length, max_cert_msg_bytes)` and abort immediately on overshoot |
  | Handshake latency regression from large PQ/X.509 chains | Uncompressed certificate chains exceed initial congestion window (`IW10` / QUIC 3x anti-amplification) | Enable `brotli(2)` or `zstd(3)` via `compress_certificate` for TLS 1.3 endpoints serving multi-cert or post-quantum chains |
  | Certificate length fingerprinting | Padding policy assumes fixed uncompressed cert sizes while compression is active | Apply TLS 1.3 record padding _after_ compression or disable certificate compression where length hiding is required |
