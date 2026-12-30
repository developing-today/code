# Research Supplement: RFC 5435 - Sieve Extension for Notifications (`enotify`)

- **Batch / Track**: `21513-b518` / Track C (`C688-C690`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: A. Melnikov, B. Leiba, W. Segmuller, and T. Martin, "Sieve Email Filtering: Extension for Notifications", RFC 5435 (Proposed Standard), January 2009, https://www.rfc-editor.org/rfc/rfc5435

## 1. Capability and Syntax

RFC 5435 defines the `"enotify"` Sieve capability, enabling scripts to emit out-of-band or email notifications via URI-addressed notification methods (such as `mailto:` in RFC 5436 or `xmpp:` in RFC 5437).

```sieve
require ["enotify", "variables"];
if header :contains "Subject" "URGENT" {
    notify :importance "1"
           :message "Urgent message received"
           "mailto:oncall@example.org";
}
```

## 2. Action Parameters and Tests

- **`notify` Action**:
  - `:from <string>`: Requested notification sender identifier (subject to server policy validation).
  - `:importance <"1" | "2" | "3">`: Priority level (`"1"` = high, `"2"` = normal [default], `"3"` = low).
  - `:options <string-list>`: Method-specific `name=value` parameters.
  - `:message <string>`: Human-readable notification text (defaults to a method-dependent summary if omitted).
  - `<method: string>`: Target notification URI.
- **Discovery Tests**:
  - `valid_notify_method <notification-uris: string-list>`: Succeeds if all listed URIs use supported schemes and valid syntax.
  - `notify_method_capability`: Queries method-specific capabilities (e.g., whether an XMPP target is currently `"online"`).
- **`encodeurl` Modifier**: When combined with RFC 5229 (`variables`), percent-encodes variable values for safe inclusion in notification URIs.

## 3. Delivery Semantics and Loop Prevention

- **Implicit `keep` Preserved**: Executing `notify` does NOT cancel the implicit `keep`; the triggering message is still delivered normally unless another action (`discard`, `fileinto`, `reject`) alters delivery.
- **Loop and Abuse Mitigations**: Implementations MUST enforce rate limits and loop-detection mechanisms (such as suppressing notifications for auto-generated messages or messages with `Auto-Submitted` headers) to prevent notification storms and amplification attacks.
