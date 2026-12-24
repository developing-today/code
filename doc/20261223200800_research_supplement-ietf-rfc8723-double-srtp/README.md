# IETF RFC 8723: Double Encryption Procedures for the Secure Real-Time Transport Protocol (SRTP)

- **Track / Cells**: Track B (`B793-B795`)
- **Batch**: `21513-b599` (`code-producer-seat`, backfill of released `21513-b598`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [IETF RFC 8723 -- Double Encryption Procedures for SRTP](https://datatracker.ietf.org/doc/html/rfc8723)

## 1. Purpose and Cryptographic Context

In Privacy Enhanced RTP Conferencing (PERC, RFC 8871), an untrusted Media Distributor (MD) needs to read and rewrite specific RTP header fields (Payload Type, Sequence Number, Marker bit, and Hop-by-Hop header extensions) to route and switch media streams without gaining access to plaintext audio/video payloads.

IETF RFC 8723 specifies the **Double SRTP** cryptographic transform: two nested AEAD SRTP passes (an **inner** End-to-End pass and an **outer** Hop-by-Hop pass) combined with a compact **Original Header Block (OHB)** appended to the inner ciphertext so receiving endpoints can verify end-to-end authenticity even after the MD legitimately modifies mutable outer RTP header fields.

## 2. Packet Processing Pipeline

### 2.1 Sender (Endpoint) Transform

1. **Inner (End-to-End) encryption**:
   - Encrypts the RTP payload using the E2E AEAD key (for example, `DOUBLE_AEAD_AES_128_GCM_AEAD_AES_128_GCM` or `DOUBLE_AEAD_AES_256_GCM_AEAD_AES_256_GCM`).
   - Associated Authenticated Data (AAD) covers the immutable RTP header fields (version, padding, extension, CSRC count, marker, PT, sequence number, timestamp, SSRC, CSRC list) excluding mutable HBH header extensions.
   - Appends the E2E authentication tag and an initial 1-byte empty **OHB** (`0x00`) to the payload.
2. **Outer (Hop-by-Hop) encryption**:
   - Treats `(inner_ciphertext || inner_tag || OHB)` as the payload and encrypts/authenticates the entire packet (including mutable header extensions) using the per-hop HBH AEAD key shared with the MD.

### 2.2 Media Distributor (Middlebox) Processing

1. Authenticates and decrypts the **outer** HBH layer using the sender-to-MD HBH key (verifying hop integrity and gaining read access to header extensions and the OHB).
2. If the MD rewrites any permitted mutable field (PT, Sequence Number, or Marker bit), it records the **original** value in the **OHB** (expanding the OHB from 1 byte up to 4 bytes with bit flags `C`, `M`, `P`, `S` indicating which original fields are present).
3. Re-encrypts the **outer** HBH layer toward each receiving participant using the MD-to-receiver HBH key.

### 2.3 Receiver (Endpoint) Verification

1. Authenticates and decrypts the **outer** HBH layer using its HBH key.
2. Reads the trailing **OHB**, reconstructs the original RTP header (restoring any PT, Sequence Number, or Marker bit rewritten by the MD), strips the OHB, and verifies/decrypts the **inner** E2E ciphertext and tag against the reconstructed header.
3. If the MD tampered with any immutable field (timestamp, SSRC, payload) or corrupted the OHB, the E2E AEAD authentication check fails and the packet is discarded.

## 3. Registered Protection Profiles and Key Derivation

RFC 8723 defines two DTLS-SRTP protection profiles (`DOUBLE_AEAD_AES_128_GCM_AEAD_AES_128_GCM` and `DOUBLE_AEAD_AES_256_GCM_AEAD_AES_256_GCM`) where the master key and salt are split into equal inner (E2E) and outer (HBH) halves when configured in a single context, or provisioned independently via the PERC KMF (inner) and local DTLS-SRTP handshake (outer).

## 4. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary RFC URL resolves (`https://datatracker.ietf.org/doc/html/rfc8723`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.
