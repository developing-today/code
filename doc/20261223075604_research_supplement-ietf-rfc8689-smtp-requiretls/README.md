# IETF RFC 8689: SMTP Require TLS Option (`REQUIRETLS`)

## Scope and Context

- **Batch / Track**: `21513-b574` / Track C (`C763-C765`)
- **Primary Specification**: [IETF RFC 8689: SMTP Require TLS Option](https://www.rfc-editor.org/info/rfc8689/) (J. Fenton, November 2019, Proposed Standard)
- **Implementation Reference**: [Postfix REQUIRETLS Support](https://www.postfix.org/REQUIRETLS_README.html)

## Two Complementary Mechanisms

Opportunistic `STARTTLS` prioritizes message delivery over transport encryption. RFC 8689 gives message senders explicit per-message control in both directions:

1. **`REQUIRETLS` SMTP Service Extension (Section 2)**:
   - Uses EHLO keyword `REQUIRETLS` (advertised only **after** `STARTTLS` has been negotiated) and adds a valueless `REQUIRETLS` parameter to `MAIL FROM` (no new SMTP verbs).
   - Requires every onward relay hop to negotiate TLS with certificate verification (trusted root chain or DANE) and validated MX naming (DNSSEC or MTA-STS), and to propagate `REQUIRETLS` forward.
   - If no acceptable MX host supports `REQUIRETLS` and passes verification, the client MUST NOT transmit the message, reporting enhanced status codes `5.7.30` (REQUIRETLS support required) or `5.7.10` (Encryption needed).
2. **`TLS-Required` Header Field (Section 3)**:
   - Syntax permits a single legal value (`TLS-Required: No`), and at most one instance MUST appear in a message.
   - Instructs sending clients to attempt delivery even if recipient-side policies such as MTA-STS (`RFC 8461`) or DANE (`RFC 7672`) would otherwise block transmission, while still negotiating `STARTTLS` if available.

## Bounce Handling and Operational Pitfalls

- **Non-Delivery Notification Redaction**: If a `REQUIRETLS` message bounces along a return path that does not support `REQUIRETLS`, dropping the bounce loses delivery failure visibility while sending the full message in plaintext leaks sensitive content. Implementations such as Postfix 3.11 follow RFC 8689 by stripping the `REQUIRETLS` requirement on the DSN and returning headers only (equivalent to `RFC 3461` `RET=HDRS`).
- **End-User Retrieval & Mediators**: Mail delivery agents should follow `RFC 8314` for IMAP/POP/submission security, and recipients handling sensitive mail should avoid user-side forwarding mediators unless reoriginated mail also enforces `REQUIRETLS`.
