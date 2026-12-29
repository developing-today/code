# RFC 10080: Updated Use of the Expires Message Header Field

- **Document:** RFC 10080 (Proposed Standard, October 2026)
- **Authors:** B. Billon (Splio), J. Levine (Standcore LLC)
- **Working Group / Area:** MAILMAINT (Mail Maintenance) / Applications and Real-Time Area (ART)
- **Updates:** RFC 4021 (Registration of Mail and MIME Header Fields)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10080/
- **DOI:** https://doi.org/10.17487/RFC10080
- **Related Specifications:** RFC 2156 (MIXER), RFC 4021, RFC 5234 (ABNF), RFC 5322 (Internet Message Format), RFC 5536 (Netnews), RFC 5598 (Internet Mail Architecture)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Scope

RFC 2156 originally defined the `Expires` header field to map X.400 expiry semantics into Internet mail, and RFC 4021 registered it with IANA as `"not for general use."` RFC 10080 updates RFC 4021 to authorize general use of the `Expires` header field across all Internet email messages (not only X.400 gateway traffic), enabling **Message Creators** (Authors/Originators per RFC 5598) to signal when a message loses its validity and **Message Readers** (Message Stores / Mail User Agents) to help users declutter expired mail.

## 2. Definition of Expiration (Section 2)

- **Consensus Meaning:** Beyond the stated date and time, the message `"loses its validity"`.
- **No Mandatory Lifecycle Action:** In deference to existing deployments, RFC 10080 intentionally defines no stricter formal semantics and mandates no automatic deletion or specific UI action by Message Readers.

## 3. Header Field Syntax (Section 3)

The syntax remains identical to RFC 2156 and RFC 4021, expressed using RFC 5234 ABNF and the `date-time` production from RFC 5322:

```abnf
expires = "Expires:" date-time CRLF
```

Example:

```text
Expires: Wed, 3 Dec 2025 17:22:57 +0000
```

## 4. Normative Rules for Message Creators and Readers

### 4.1 Advice to Message Creators (Section 4)

- Message Creators MAY include an `Expires` header field with a relevant timestamp when a message has a known validity window (such as commercial newsletters with time-limited offers, event announcements, social notifications, or periodic digests).
- **Cardinality Rule:** Message Creators **MUST NOT** include more than one `Expires` header field in a single message.

### 4.2 Advice to Message Readers (Section 5)

- Mailbox providers, webmail clients, and MUAs MAY de-emphasize or hide expired messages and MAY expose user-configurable rules or bulk cleanup views for expired mail.
- **No Automatic Discard/Rejection:** Mail software **MUST NOT** discard or reject a message based solely on the presence or value of an `Expires` header field.
- **No Unconfigured Deletion:** Mail software **SHOULD NOT** delete messages whose `Expires` timestamp is in the past unless explicitly configured to do so by the mailbox owner.

## 5. Interoperability and Security Considerations

### 5.1 Interoperability (Section 6)

- Because `Expires` lacked a general Internet email definition previously, legacy non-X.400 implementations might theoretically attach incompatible semantics to the field name, though no real-world conflicts were observed by the authors.

### 5.2 Security Considerations (Section 7)

- The `Expires` value is fully sender-controlled and untrusted without external reputation context.
- **Abuse Scenarios:**
  - _Past timestamp:_ Spammers may set an already-expired date to hide spam from user review/reporting while poisoning adaptive filters with unflagged messages.
  - _Immediate-future timestamp:_ Attackers may expire a lure right after expected interaction so recipients cannot locate the message later to report abuse.
  - _Distant-future timestamp:_ Senders may set a far-future date hoping to keep messages prominent in the inbox.
- **Trust Boundary:** `Expires` is strictly a display/organization signal and is unsuitable as a spam, fraud, or legitimacy indicator.

## 6. IANA Considerations (Section 8)

IANA updated the `"Expires"` entry in the `"Permanent Message Headers Field Names"` registry:

| Field                    | Value       |
| ------------------------ | ----------- |
| Header Field Name        | `Expires`   |
| Protocol                 | `mail`      |
| Status                   | `standard`  |
| Author/Change Controller | `IETF`      |
| Trace                    | `no`        |
| Reference                | `RFC 10080` |

## 7. Conformance Checklist

1. Format `Expires:` strictly using RFC 5322 `date-time` syntax and emit at most one `Expires` header per message.
2. Never reject or drop inbound mail solely because `Expires` is present or in the past.
3. Gate any automatic deletion of expired mail behind explicit mailbox-owner opt-in configuration.
4. Exclude `Expires` timestamps from spam/legitimacy trust decisions.
