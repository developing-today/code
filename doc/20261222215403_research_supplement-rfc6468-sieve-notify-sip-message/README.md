# RFC 6468: Sieve Notification Mechanism -- SIP MESSAGE

- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Batch / Cells**: `21513-b554` / Track C (`C736-C738`)
- **Primary Sources**:
  - [RFC 6468 -- Sieve Notification Mechanism: SIP MESSAGE](https://www.rfc-editor.org/info/rfc6468/)
  - [RFC Editor Subject Index -- Sieve](https://www.rfc-editor.org/subjects/sieve/)

## 1. Scope and Protocol Mapping

RFC 6468 (Proposed Standard, February 2012, A. Melnikov, B. Leiba, and K. Li) defines a notification method for the Sieve Email Filtering `enotify` extension (RFC 5435) using Session Initiation Protocol (SIP, RFC 3261) `MESSAGE` requests (RFC 3428). A basic Sieve action takes the form:

```sieve
notify "sip:romeo@example.com;method=MESSAGE";
```

No new Sieve tags are added to the `notify` action; the mechanism maps existing RFC 5435 parameters onto SIP `MESSAGE` headers and UTF-8 message bodies.

## 2. Normative Requirements & RFC 5435 Conformance

Per RFC 6468 Sections 2 and 4:

- **Source & Timestamp Headers**: The notification source is carried in the SIP `From:` header field mapped from the Sieve `:from` tag. Notifications MAY include a SIP `Date` header containing the generation timestamp.
- **Body Encoding and Size Limits**: The SIP `MESSAGE` body is encoded in UTF-8 (RFC 3629). Implementations SHOULD NOT modify notification text except to enforce SIP `MESSAGE` length limits (RFC 3428 Section 8) or site privacy/confidentiality policies.
- **No Triggering Email Body Leakage**: In no case is the actual triggering email message body included in the default SIP notification, and implementations MUST NOT include extraneous information not specified in the `notify` parameters.
- **Optional Tags & Unknown URI Parameters**: Implementations MAY ignore `:importance` and `:options` (handling of `:options` is implementation-specific) and MUST ignore unknown SIP URI parameters as if they were not present.
- **Credentials & Auditing**: The Sieve engine MAY authenticate to the SIP infrastructure using server-wide credentials/certificates across all scripts, or MAY use per-user Sieve-engine credentials for auditing.

## 3. Security and Operational Takeaways

- **Strict Data Minimization**: Excluding the triggering email body by default prevents sensitive mail content from leaking over instant-messaging/SIP channels or exceeding SIP `MESSAGE` MTU/size ceilings.
- **Forward-Compatible URI Parsing**: Ignoring unrecognized URI parameters ensures Sieve scripts remain portable across SIP notification implementations.
