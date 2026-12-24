# Research Supplement: RFC 8457 -- IMAP "$Important" Keyword and "\Important" Special-Use Attribute

- **Batch**: `21513-b433` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C574-C576`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc8457/ (B. Leiba; IETF Proposed Standard, EXTRA WG, September 2018, DOI `10.17487/RFC8457`)

## 1. Purpose and Scope

RFC 8457 defines two complementary IMAP mechanisms to represent message importance separately from the standard `\Flagged` system flag:

1. The **`$Important`** message keyword (registered in the IANA IMAP Keywords registry per RFC 5788).
2. The **`\Important`** mailbox special-use attribute (extending RFC 6154's `use-attr` ABNF grammar).

In addition, RFC 8457 creates the IANA **IMAP Mailbox Name Attributes** registry (shared with JMAP for Mail), establishing formal governance for mailbox name attributes referenced in RFC 3501 Section 7.2.2 and RFC 6154.

## 2. Formal Syntax and Protocol Semantics

- **ABNF Extension (Section 3.1)**:
  ```abnf
  use-attr =/ "\Important"
  ```
- **`$Important` vs. `\Flagged`**: Clients typically display a distinct, lesser visual indicator for `$Important` compared to `\Flagged`, allowing automated classifiers (server-side heuristics or Sieve rules) or users to mark messages as important without overloading user-starred/flagged state.
- **`\Important` Special-Use Mailbox**: A mailbox carrying the `\Important` attribute in `LIST` responses (or created via `CREATE ... (USE (\Important))`) designates the mailbox containing messages classified as important.
- **Registry Governance (Section 6.2)**: Attribute names in the IANA IMAP Mailbox Name Attributes registry are registered without the leading backslash (`\`), conventionally capitalized, and treated as case-insensitive US-ASCII strings.

## 3. Operational and Security Notes

- **Channel Protection**: RFC 8457 defers transport security to RFC 3501 Section 11 (e.g., `STARTTLS` / TLS) because importance metadata can reveal sensitive prioritization signals if exposed in cleartext.
- **Interoperability**: Shared registry alignment between IMAP and JMAP ensures consistent attribute semantics across legacy IMAP clients and modern JMAP mailstores.

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm RFC 8457 URL resolves and verify ABNF extension and IANA registry details against RFC 8457 Sections 3 and 6.
