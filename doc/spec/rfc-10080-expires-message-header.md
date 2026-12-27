# RFC 10080: Updated Use of the Expires Message Header Field

- **Status:** Proposed Standard (October 2026)
- **Authors:** B. Billon, J. Levine (IETF MAILMAINT)
- **Updates:** RFC 4021
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc10080/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 10080 extends the `Expires` email message header field -- originally defined for X.400 gateway interoperability in RFC 2156 and registered in RFC 4021 as "not for general use" -- to general Internet email. It gives message creators a standardized way to declare a timestamp after which a message loses its validity (for example, time-limited promotional offers, one-time codes, event announcements, or ephemeral notices), while preserving mailbox owner control over retention and deletion.

## 2. Syntax

Using ABNF (RFC 5234) and the `date-time` production from RFC 5322:

```abnf
expires = "Expires:" date-time CRLF
```

### Generation Constraints

- A Message Creator **MUST NOT** include more than one `Expires` header field in a message.
- The field value **MUST** conform to RFC 5322 `date-time` syntax.
- No formal machine-enforced semantic action is mandated at expiration; the header expresses only that beyond the stated date and time, the message loses its validity.

## 3. Message Reader and Mail Software Behavior

RFC 10080 separates creator intent from mailbox-side handling to avoid accidental data loss:

- **No Automatic Rejection or Silent Discard:** Mail transfer agents, delivery agents, mailbox providers, webmail interfaces, and MUAs **MUST NOT** discard or reject a message solely on the basis of its `Expires` header field (including when the timestamp is already in the past at delivery time).
- **No Unconfigured Deletion:** Mail software **SHOULD NOT** delete messages whose `Expires` timestamp has passed unless the mailbox owner has deliberately configured automated expiration cleanup.
- **Permitted UX Handling:** Message Readers **MAY** de-emphasize, visually mark, hide, or fold expired messages, and **MAY** offer user-controlled cleanup, bulk-delete, or retention policies driven by the `Expires` timestamp.

## 4. Security and Abuse Considerations

- **Untrusted Timestamps:** Because any sender can emit an arbitrary `Expires` header, untrusted Message Creators can forge past, near-future, or far-future dates.
  - A forged past or near-future date could attempt to hide unwanted or abusive messages from normal review if a reader hides expired messages aggressively.
  - A forged far-future date could attempt to pin or prolong visibility in expiration-sorted views.
- **Not a Spam or Fraud Signal:** The presence, absence, or value of `Expires` is unsuitable on its own for spam, phishing, or fraud classification.
- **Integrity Protection:** If `Expires` is used in workflows where expiration metadata matters, senders should cover it under DKIM signing so intermediaries cannot alter the timestamp without invalidating the signature.

## 5. IANA Considerations

RFC 10080 updates the `Expires` registration in the IANA Permanent Message Header Field Names registry:

| Field                    | Registered Value |
| ------------------------ | ---------------- |
| Header Field Name        | `Expires`        |
| Applicable Protocol      | `mail`           |
| Status                   | `standard`       |
| Author/Change Controller | `IETF`           |
| Trace                    | `no`             |
| Specification Document   | RFC 10080        |

## 6. Conformance Checklist

1. Emit at most one `Expires` header per message, formatted strictly as RFC 5322 `date-time`.
2. Never reject or drop incoming messages solely due to an `Expires` value.
3. Require explicit mailbox-owner opt-in before automatically deleting expired messages.
4. Treat `Expires` as advisory metadata from an untrusted source in UI and filtering logic.
