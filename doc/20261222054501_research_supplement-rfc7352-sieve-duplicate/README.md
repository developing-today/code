# Research Supplement: RFC 7352 -- Sieve Email Filtering: Detecting Duplicate Deliveries

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track C (`C697-C699`)
- **Primary Standard**: IETF RFC 7352 (September 2014), _Sieve Email Filtering: Detecting Duplicate Deliveries_
- **Related Standards**: RFC 5228 (Sieve Base), RFC 5322 (Internet Message Format -- `Message-ID`), RFC 5229 (Sieve Variables)
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Motivation

Users subscribed to multiple mailing lists or cc'd directly alongside a list alias frequently receive multiple copies of the same email message. RFC 7352 defines the `"duplicate"` capability and the `duplicate` test for Sieve (RFC 5228), enabling scripts to detect whether a message carrying a previously seen unique identifier has already been delivered within a configurable time window and take actions such as `fileinto`, `discard`, or flagging.

## 2. Capability and Syntax

Scripts MUST declare `require ["duplicate"];` before invoking the `duplicate` test.

```text
Usage: duplicate [":handle" <handle: string>]
                 [":header" <header-name: string> /
                  ":uniqueid" <value: string>]
                 [":seconds" <timeout: number>]
                 [":last"]
```

### 2.1 Tagged Arguments

| Argument                | Default                                   | Normative Semantics (RFC 7352 Section 3)                                                                                                                          |
| :---------------------- | :---------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `:header <header-name>` | `"Message-ID"`                            | Extracts the unique ID from the first occurrence of the named header field (unfolded, leading/trailing whitespace stripped). Mutually exclusive with `:uniqueid`. |
| `:uniqueid <value>`     | (none)                                    | Supplies an explicit string value (often constructed via `variables` extension) as the deduplication key. Mutually exclusive with `:header`.                      |
| `:handle <handle>`      | `""` (empty)                              | Namespaces the tracking database so independent tests in the same or different scripts do not collide on the same `Message-ID`.                                   |
| `:seconds <timeout>`    | Site default (typically 7 days = 604800s) | Expiration duration in seconds for the recorded entry. Implementations MAY enforce a site maximum cap.                                                            |
| `:last`                 | Off (measure from first sighting)         | Resets the expiration timer on every subsequent duplicate match (sliding window) rather than measuring strictly from initial delivery.                            |

## 3. Evaluation Semantics and Edge Cases

1. **Missing Header**: When using the default `Message-ID` or an explicit `:header`, if the specified header is absent from the message, `duplicate` MUST evaluate to `false` and MUST NOT record any entry in the tracking database.
2. **Exact-String Matching**: Unique IDs and `:handle` values are compared octet-for-octet (case-sensitive). Header field names in `:header` are case-insensitive per RFC 5322.
3. **Recording Timing (Side Effects)**: Recording the unique ID into the duplicate-tracking store MUST NOT occur if the Sieve script aborts with a runtime error before completing execution, and SHOULD be deferred until script execution succeeds so a transient failure does not falsely mark a retried delivery as a duplicate.
4. **Multiple Invocations in One Script**: If the same `duplicate` test (same key and `:handle`) is evaluated multiple times during a single script execution for one message, it MUST return the same boolean result on each evaluation rather than treating the first evaluation within the same delivery as a prior delivery.
5. **Interaction with `discard` / `fileinto` / `keep`**: The `duplicate` test itself is purely a test (not an action); it does not cancel the implicit `keep` unless the script body executes an action such as `discard` or `fileinto`.

## 4. Security and Operational Considerations

- **Storage Exhaustion / DoS**: Attackers can send messages with unbounded distinct `Message-ID` headers or large `:uniqueid` values. Implementations SHOULD hash or bound stored keys, cap `:seconds` to a site-configured maximum, and enforce per-user entry limits with LRU or TTL eviction.
- **Spoofed `Message-ID` Collisions**: Because `Message-ID` is sender-controlled, an attacker who guesses or reuses a legitimate `Message-ID` could cause a victim's script to `discard` a legitimate message. Using `:handle` scoped to trusted folders or combining `:uniqueid` with authenticated envelope/header fields mitigates targeted suppression.
- **Privacy**: Tracking databases SHOULD store cryptographic digests (e.g., SHA-256 of `(handle, uniqueid)`) rather than plaintext header values.

## 5. Implementation & Audit Checklist for Spec-Gen

- Enforce compile-time mutual exclusion between `:header` and `:uniqueid`.
- Ensure per-delivery evaluation snapshots the tracking lookup so repeated `duplicate` calls within a single message delivery are consistent.
- Defer persistent store writes until after Sieve action execution commits, avoiding false positives on retried LMTP/SMTP deliveries.
- Verify `:last` updates the TTL on hit while non-`:last` preserves the original insertion timestamp.
