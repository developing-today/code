# IETF RFC 8871: A Solution Framework for Private Media in Privacy Enhanced RTP Conferencing (PERC)

- **Track / Cells**: Track B (`B790-B792`)
- **Batch**: `21513-b595` (`code-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [IETF RFC 8871 -- PERC Solution Framework](https://datatracker.ietf.org/doc/html/rfc8871)

## 1. Problem Statement and Trust Model

In traditional centralized RTP/WebRTC conferencing, a Selective Forwarding Unit (SFU) or Multipoint Control Unit (MCU) terminates DTLS-SRTP from every participant, decrypts media packets, rewrites RTP header fields (such as sequence numbers, payload types, SSRC, or audio-level extensions) to switch and forward streams, and re-encrypts toward each receiver. This forces participants to trust the cloud-hosted media server with plaintext audio and video.

IETF RFC 8871 defines the **Privacy Enhanced RTP Conferencing (PERC)** solution framework so that untrusted cloud **Media Distributors (MDs)** can switch, forward, drop, and congestion-control RTP streams without ever gaining access to the End-to-End (E2E) media encryption keys.

## 2. Core Entities and Separation of Duties

PERC partitions conferencing infrastructure into trusted and untrusted domains:

1. **Endpoints (Trusted)**: Conference participants that originate and render media. They hold both End-to-End (E2E) keys and Hop-by-Hop (HBH) keys.
2. **Key Management Function (KMF) (Trusted)**: A trusted key server (distinct from the untrusted media host) that authenticates endpoints and distributes the conference E2E key material.
3. **Media Distributor (MD) (Untrusted)**: A switching middlebox (SFU-like) authorized to read and modify a strictly constrained set of RTP header fields (needed for packet forwarding, RTCP feedback, and congestion control) using HBH keys, while remaining cryptographically unable to decrypt E2E media payloads or forge E2E-authenticated header fields.
4. **Call Processing / Signaling (Untrusted for Media)**: Coordinates conference setup and DTLS-SRTP transport sessions without seeing E2E keys.

## 3. Cryptographic Architecture: Double SRTP and Key Exchange

### 3.1 Double Encryption (RFC 8723 Integration)

PERC uses the **Double SRTP** transform (specified in RFC 8723) to apply two nested layers of authenticated encryption to each RTP packet:

- **Inner (End-to-End) layer**: Encrypts the RTP payload and authenticates immutable E2E header fields (including the Original Header Block, OHB, preserving the original PT, sequence number, and marker bit) using the E2E key shared only among endpoints and the KMF.
- **Outer (Hop-by-Hop) layer**: Encrypts the already-inner-encrypted payload plus mutable RTP header extensions and authenticates the full packet between each endpoint and the MD using per-hop HBH keys.

If the MD modifies an allowed mutable header field (such as sequence number or payload type), the original value is preserved inside the authenticated OHB so receiving endpoints can reconstruct the exact original header before verifying and decrypting the E2E inner layer.

### 3.2 Key Distribution via DTLS-SRTP Tunnel

- **HBH keys**: Derived directly from a standard DTLS-SRTP handshake between each endpoint and the MD.
- **E2E keys**: Distributed from the trusted KMF to each endpoint over an end-to-end authenticated **DTLS-SRTP tunnel** (tunnelled through the MD via the Key Distributor / MDD protocol in RFC 8870) so the MD forwards handshake packets without being able to read or tamper with the E2E master key.

## 4. Security Properties and Operational Constraints

- **Confidentiality against honest-but-curious or compromised MDs**: Compromising the cloud SFU exposes routing metadata (timing, packet sizes, SSRCs, participant membership) but not media plaintext.
- **Replay and injection resistance**: Distinct E2E keys per conference and per-sender SSRC/ROC tracking prevent the MD from injecting forged media or replaying packets across sessions.
- **No server-side transcoding**: Because the MD cannot decrypt media payloads, server-side audio mixing or video transcoding is impossible; endpoints must rely on simulcast or SVC layers forwarded selectively by the MD.

## 5. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary RFC URL resolves (`https://datatracker.ietf.org/doc/html/rfc8871`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.
