# Research Supplement: RFC 8870 Encrypted Key Transport (EKT) for DTLS and Secure RTP

- **Batch**: `21513-b392` (Track B, cells `B520-B522`)
- **Primary Sources**:
  - C. Jennings, J. Mattsson, D. McGrew, D. Wing, and F. Andreasen, "Encrypted Key Transport for DTLS and Secure RTP," RFC 8870, January 2021 (<https://www.rfc-editor.org/info/rfc8870/>)
  - IANA RTP Parameters Registry (EKT Message Types): <https://www.iana.org/assignments/rtp-parameters>

## 1. Problem Statement and Conference Keying

RFC 8870 defines Encrypted Key Transport (EKT) to distribute SRTP master keys in decentralized multi-party conferences without per-sender signaling round trips or RTCP bandwidth bottlenecks. EKT separates hop-by-hop keys (accessible to a Media Distributor) from end-to-end SRTP media keys (protected by a shared conference `EKTKey` distributed over DTLS-SRTP).

## 2. Wire Format and Backward Trailer Parsing

- **Message Types**: EKT appends either a `ShortEKTField` (message type `0`) or a `FullEKTField` (message type `2`) to the tail of an SRTP packet.
- **Backward Parsing**: Because the encrypted SRTP payload length is not known prior to decryption, receivers inspect the **final byte** of the packet to identify the EKT trailer format and parse backward from the end.
- **FullEKTField Processing**:
  1. Look up the EKT parameter set (`EKTKey`, `EKTCipher`, and `srtp_master_salt`) by Security Parameter Index (`SPI`); fail authentication immediately if no matching SPI exists.
  2. Authenticate and decrypt `EKTCiphertext` using `EKTCipher` (`D(K, C)`); on authentication failure, abort EKT processing and discard the SRTP packet.
  3. Recover `SRTP Master Key`, `SSRC`, and Rollover Counter (`ROC`) from `EKTPlaintext`, verifying that the embedded `SSRC` matches the received SRTP packet's `SSRC` before accepting the key.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 8870 and IANA URLs resolve.
