# Research Supplement: RFC 5429 - Sieve Reject and Extended Reject Extensions

- **Batch / Track**: `21513-b516` / Track C (`C685-C687`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: A. Stone and A. Melnikov, "Sieve Email Filtering: Reject and Extended Reject Extensions", RFC 5429 (Proposed Standard), March 2009, https://www.rfc-editor.org/rfc/rfc5429

## 1. Overview and Capabilities

RFC 5429 defines two Sieve capabilities -- `"reject"` (updating and replacing the original `reject` extension from RFC 3028) and `"ereject"` (extended reject) -- that allow mail filtering scripts to refuse unwanted messages with a UTF-8 reason string.

```sieve
require ["ereject"];
if size :over 20M {
    ereject "Message exceeds 20 MB mailbox limit.";
}
```

## 2. Semantic Differences: `ereject` vs. `reject`

- **`ereject <reason: string>`**:
  - Designed to minimize backscatter spam by requiring protocol-level refusal (for example, an SMTP or LMTP `550 5.7.1` response) whenever the Sieve script runs during message reception.
  - Implementations MAY refuse to support `ereject` in environments where protocol-level rejection is impossible, or fall back to sending a Delivery Status Notification (DSN) / MDN only when necessary and safe against forged return paths.
  - Because SMTP response lines are limited to US-ASCII unless extensions apply, `ereject` implementations may downgrade or sanitize non-ASCII UTF-8 reason text when emitting SMTP replies.
- **`reject <reason: string>`**:
  - Preserves compatibility with RFC 3028 semantics by sending a Message Disposition Notification (MDN, RFC 3798) containing the full UTF-8 reason text back to the envelope sender (or refusing at SMTP/LMTP when configured and no non-ASCII text would be lost).
  - If the envelope `MAIL FROM` address is null (`<>`), no MDN/DSN bounce is generated to prevent mail loops.

## 3. Interaction with Other Sieve Actions

- Both `reject` and `ereject` cancel the implicit `keep`.
- Both actions are mutually exclusive with `keep`, `fileinto`, `redirect`, `vacation`, and each other within the same script execution; combining them produces a runtime or compile-time error.
- For multi-recipient SMTP transactions, a single recipient's `ereject` during `DATA` cannot selectively reject only one recipient unless LMTP (RFC 2033) per-recipient status codes are used.
