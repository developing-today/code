# Research Supplement: RFC 6533 -- Internationalized Delivery Status and Disposition Notifications

- **Track / Cells**: Track C (`C757-C759`)
- **Batch**: `21513-b570` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - [RFC 6533: Internationalized Delivery Status and Disposition Notifications](https://www.rfc-editor.org/info/rfc6533/) (T. Hansen, Ed., C. Newman, A. Melnikov; Standards Track; February 2012; obsoletes RFC 5337)
  - [RFC Editor EAI Subject Index](https://www.rfc-editor.org/subjects/eai/)

## 1. Purpose and Scope in the EAI Suite

RFC 6533 extends Delivery Status Notifications (DSNs: RFC 3461, RFC 3464), Message Disposition Notifications (MDNs: RFC 3798), and `multipart/report` (RFC 6522) so mail transfer agents and user agents can emit bounce reports and read/disposition receipts for internationalized email addresses and UTF-8 headers (RFC 6530, RFC 6531, RFC 6532).

## 2. Key Extensions and Media Types

### 2.1 `utf-8` Address Type and 7-Bit Fallback

- Registers the `utf-8` mail address type for DSN and MDN recipient fields (`Original-Recipient`, `Final-Recipient`).
- Defines a 7-bit encoding form (`utf-8-enc-addr`) so an internationalized address can still be carried inside a `message/delivery-status` body part or an SMTP `ORCPT` parameter when communicating with an SMTP server that does not advertise `SMTPUTF8`.

### 2.2 Global Report Media Types

RFC 6533 registers UTF-8-capable equivalents for `multipart/report` subparts:

- **`message/global-delivery-status`**: UTF-8 equivalent of `message/delivery-status` (second part of `multipart/report`). Permits UTF-8 in `Diagnostic-Code:` (which SHOULD remain in `i-default` language per RFC 2277) and introduces `Localized-Diagnostic:` fields tagged with distinct BCP 47 language tags (RFC 5646).
- **`message/global-disposition-notification`**: UTF-8 equivalent of `message/disposition-notification` (second part of `multipart/report`). Permits UTF-8 in `failure-field`, `error-field`, and `warning-field`.
- **`message/global-headers`**: UTF-8 equivalent of `text/rfc822-headers`, allowing returned headers to preserve UTF-8 octets directly (paired with `message/global` from RFC 6532).

Because these media types contain raw UTF-8 octets (with the 8th bit set), a content-transfer-encoding is required whenever they traverse a 7-bit-only transport.

## 3. Security and Operational Takeaways

1. **Automated report abuse**: Automated generation of DSNs and MDNs without sender authentication enables backscatter and presence-probing attacks; EAI report generators must enforce the same rate-limiting and bounce-suppression controls as ASCII DSN/MDN handlers.
2. **UTF-8 hygiene**: All UTF-8 fields inherit RFC 3629 well-formedness and security requirements, and duplicate language tags across `Localized-Diagnostic:` headers are forbidden.
