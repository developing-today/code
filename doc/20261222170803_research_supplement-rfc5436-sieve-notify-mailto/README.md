# Research Supplement: RFC 5436 -- Sieve Notification Mechanism: mailto

- **Programme**: `developing-today/code #20785` / `#21513` (`Refs #18437`)
- **Track / Items**: Track C (`C724-C726`)
- **Batch**: `21513-b545` (`code-producer-seat`)
- **Primary Sources**:
  - B. Leiba, M. Haardt (January 2009), _Sieve Notification Mechanism: mailto_, IETF RFC 5436 (Standards Track; Updates RFC 3834): https://www.rfc-editor.org/info/rfc5436/
  - A. Melnikov, B. Leiba, W. Segmuller, T. Martin (January 2009), _Sieve Email Filtering: Extension for Notifications_, IETF RFC 5435: https://www.rfc-editor.org/info/rfc5435/

## 1. Framework Role and URI Header Distinction (C724)

The Sieve `enotify` extension (`RFC 5435`) defines a URI-driven `notify` action for triggering external notifications without prescribing a single transport; however, `RFC 5435` mandates implementation of the `mailto` method (`RFC 5436`) to guarantee script portability across Sieve engines.

- **Triggering vs. Notification Message**: Executing `notify` with a `mailto:` URI generates a brand-new RFC 5322 email ("notification message") alerting a recipient about the incoming email ("triggering message").
- **URI Headers vs. Message Headers (Section 2.1)**: Standard `mailto` URIs may embed query-string header fields (`name=value`). `RFC 5436` terms these **"URI headers"** to distinguish them cleanly from **"message headers"** present in the triggering message or emitted in the generated notification message.

## 2. Notify Tag Semantics and Capability Testing (C725)

`RFC 5436` specifies exact semantics for each `enotify` tag and test under the `mailto` method:

| Sieve Construct                         | RFC 5436 `mailto` Semantics                                                                                                                                                                                               |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `notify_method_capability` (`"online"`) | Returns `"yes"` or `"no"` **only** if the Sieve processor can determine with certainty whether the notification recipients are online and logged in; otherwise returns `"maybe"`.                                         |
| `:from`                                 | Overrides the default sender in the RFC 5322 `From` header of the notification message. Implementations MAY also use this address in the RFC 5321 `MAIL FROM` envelope sender, or use a dedicated bounce mailbox instead. |
| `:importance`                           | Implementations MAY map this value to a priority or importance indicator on the notification message (e.g., visual indicator or commonly used priority header).                                                           |
| `:options`                              | Not used by the `mailto` notification method.                                                                                                                                                                             |
| `:message`                              | When present, sets the `Subject` of the notification message and overrides all other subject-selection mechanisms. Its value SHOULD NOT normally be truncated, though truncating excessively long values is sensible.     |

## 3. Duplicate Suppression, Batching, and Loop Prevention (C726)

### Duplicate Suppression and Batching

- Implementations SHOULD NOT send duplicate notifications to the same recipient address from a single Sieve script invocation.
- Batching multiple notifications destined for the same address within a short time window is explicitly recognized as useful for reducing notification storms.
- Per `RFC 5435`, executing `notify` MUST NOT cancel the implicit `keep`, and administrators MUST be able to rate-limit or cap the number of `notify` actions per script invocation and log usage to prevent abuse.

### Updates to RFC 3834: `Auto-Submitted: auto-notified` (Sections 2.7.1 & 6)

To prevent email notification loops across automated mailers and gateways, `RFC 5436` updates `RFC 3834` (_Recommendations for Automatic Responses to Electronic Mail_) by registering the `Auto-Submitted` header keyword **`auto-notified`** with IANA:

- **Required Parameters**: `owner-email` and/or `owner-token` -- at least one MUST be present, identifying the owner of the Sieve script that generated the notification message.
- **Gateway Preservation**: Email gateway developers should preserve email trace headers and the `Auto-Submitted` header field so downstream processors can detect automated notifications and halt recursive loops.

## 4. Engineering Takeaways for Mail-Filtering Engines

- **Strict Loop Guard**: Always emit `Auto-Submitted: auto-notified` with `owner-email` or `owner-token`, and refuse to trigger `mailto` notifications on incoming messages already carrying automated-response markers.
- **Bounce Isolation**: Prefer a dedicated bounce-handling envelope sender (`MAIL FROM`) rather than blindly mirroring `:from`, preventing backscatter if a notification target bounces.
- **Deterministic Precedence**: Enforce `:message` > URI header `subject` > default subject fallback, and reject or ignore unused `:options` consistently per method spec.
