# Research Supplement: RFC 5437 -- Sieve Notification Mechanism: XMPP

- **Programme**: `developing-today/code #20785` / `#21513` (`Refs #18437`)
- **Track / Items**: Track C (`C727-C729`)
- **Batch**: `21513-b547` (`code-producer-seat`)
- **Primary Sources**:
  - P. Saint-Andre, A. Melnikov (January 2009), _Sieve Notification Mechanism: Extensible Messaging and Presence Protocol (XMPP)_, IETF RFC 5437 (Standards Track): https://www.rfc-editor.org/info/rfc5437/
  - A. Melnikov, B. Leiba, W. Segmuller, T. Martin (January 2009), _Sieve Email Filtering: Extension for Notifications_, IETF RFC 5435: https://www.rfc-editor.org/info/rfc5435/

## 1. Framework Profile and XMPP Stanza Requirements (C727)

`RFC 5437` defines the Standards Track profile of the Sieve `enotify` framework (`RFC 5435`) that delivers instant email notifications over the **Extensible Messaging and Presence Protocol (XMPP / Jabber)** using `xmpp:` URIs.

- **Mandatory Stanza Type (Section 2.7)**: Every notification emitted by the `xmpp` mechanism **MUST** be formatted as an XMPP `<message/>` stanza targeting the JID specified by the `xmpp:` URI.
- **Basic Action Behavior (Section 3.1)**: When a Sieve `notify` action supplies only the `xmpp:` method URI (without `:message` or URI query keys), the Sieve engine generates the XML character data of `<body/>` and `<subject/>` from local configuration and includes a URI pointing to the triggering email message.

## 2. Sieve Notify Tag Mapping and Precedence (C728)

`RFC 5437` specifies exact mapping and optionality rules for `enotify` tags under the `xmpp` method:

| Sieve Tag     | RFC 5437 `xmpp` Semantics                                                                                                                                                          |
| ------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `:message`    | When included, **MUST** be mapped to the XMPP `<body/>` element, **overriding** any `body` query key present in the `xmpp:` URI. If omitted, there is no recommended default text. |
| `:from`       | Optional; an implementation **MAY** ignore `:from`.                                                                                                                                |
| `:importance` | Optional; an implementation **MAY** ignore `:importance`.                                                                                                                          |
| `:options`    | Has no special meaning for the `xmpp` mechanism; handling is implementation-specific and an implementation **MAY** ignore it.                                                      |

## 3. Conformance, Text Integrity, and Information Minimization (C729)

`RFC 5437` enforces three key operational and privacy conformance rules on XMPP Sieve notification emitters:

1. **Preserve Notification Text (UTF-8 Native)**: An implementation **SHOULD NOT** modify the final notification text (for example, to limit length), because XMPP character data is natively encoded in `UTF-8` and does not require character-set transcoding. However, a specific deployment **MAY** truncate text where operational constraints apply (e.g., if recipients pay per character or byte for XMPP delivery).
2. **Optional Timestamp**: A notification sent via the `xmpp` mechanism **MAY** include a timestamp within the textual notification message.
3. **No Extraneous Data Disclosure**: An implementation **MUST NOT** include any other extraneous information that was not specified in the parameters to the `notify` action -- preventing accidental leakage of triggering email headers, body snippets, or internal server metadata into third-party XMPP stanzas.

## 4. Engineering Takeaways for Notification Gateway Specs

- **Enforce Strict Precedence**: Map `:message` -> `<body/>` ahead of any `body` key in the `xmpp:` URI, and keep XML escaping strict to prevent stanza injection.
- **Minimize Leakage by Default**: Enforce the `MUST NOT include extraneous information` rule in unit tests so unsolicited email headers or message bodies never leak into XMPP payloads.
- **Avoid Unnecessary Transcoding**: Pass `UTF-8` text straight through to XML character data and gate any truncation policy behind an explicit operator setting.
