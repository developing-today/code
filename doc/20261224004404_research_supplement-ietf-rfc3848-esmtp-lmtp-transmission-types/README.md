# Research Supplement: IETF RFC 3848 -- ESMTP and LMTP Transmission Types Registration

- **Track / Cells**: Track E (`E805-E807`)
- **Batch**: `21513-b608` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - IETF RFC 3848 (July 2004, Standards Track): _ESMTP and LMTP Transmission Types Registration_: https://www.rfc-editor.org/info/rfc3848/
  - IANA Mail Transmission Types Registry: https://www.iana.org/assignments/smtp

## 1. Purpose and Registered Keywords

RFC 3848 registers seven mail transmission type keywords in the IANA Mail Parameters (`WITH` Protocol Types) registry for use in the `with` clause of Internet message `Received:` trace headers, extending the original `SMTP` and `ESMTP` values to record whether transport encryption (`STARTTLS`, RFC 3207) and/or SMTP authentication (`AUTH`, RFC 2554 / RFC 4954) were successfully negotiated on that hop:

| Keyword   | Base Protocol   | `STARTTLS` (`S`) | `AUTH` (`A`) |
| :-------- | :-------------- | :--------------- | :----------- |
| `ESMTPA`  | ESMTP           | No               | Yes          |
| `ESMTPS`  | ESMTP           | Yes              | No           |
| `ESMTPSA` | ESMTP           | Yes              | Yes          |
| `LMTP`    | LMTP (RFC 2033) | No               | No           |
| `LMTPA`   | LMTP (RFC 2033) | No               | Yes          |
| `LMTPS`   | LMTP (RFC 2033) | Yes              | No           |
| `LMTPSA`  | LMTP (RFC 2033) | Yes              | Yes          |

## 2. Trace Semantics and Security Boundaries

RFC 3848 Section 3 highlights key security and auditing boundaries for interpreting `Received:` `with` tokens:

1. **Single-hop scope only**: A `with ESMTPS` or `with ESMTPSA` clause describes only the single hop terminating at the server that prepended that `Received:` header; it makes no assertion about earlier or subsequent hops, nor does it imply end-to-end encryption.
2. **Trust boundary**: `Received:` headers below the first server trusted by the reader can be trivially forged by the sender or untrusted relays.
3. **High-level framing indicator**: The `S` suffix indicates that `STARTTLS` was negotiated to provide transport encryption, not necessarily that the peer certificate was verified against a trusted CA or DANE/MTA-STS policy. Likewise, `A` indicates successful SMTP `AUTH`, not that the authenticated identity matches the RFC 5322 `From:` header.

## 3. Operational Use in Mail-Path Auditing

Comparing the `with` clause across historical deliveries on the same trusted hop (for example, detecting a regression from `ESMTPS` to plain `ESMTP`) provides a lightweight operational signal for broken TLS certificates, misconfigured `STARTTLS` upgrades, or downgrade interference.
