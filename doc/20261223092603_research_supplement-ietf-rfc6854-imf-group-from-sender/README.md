# Research Supplement: IETF RFC 6854 -- Group Syntax in `From:` and `Sender:` Header Fields

- **Batch**: `21513-b577` (`code-producer-seat`)
- **Track / Items**: Track E (`E766-E768`)
- **Primary / Reference Sources**:
  - IETF RFC 6854 Info Page -- https://www.rfc-editor.org/info/rfc6854/
  - RFC 6854 Syntax & Applicability Reference -- https://minket.com/rfc/6854
- **Scope**: Additive documentation supplement (`compiled_by_producer: false`). Refs #21513, Refs #18437, Refs #20785.

## 1. Motivation and Scope of the RFC 5322 Update

Published in March 2013 by B. Leiba (Proposed Standard, DOI `10.17487/RFC6854`), RFC 6854 updates RFC 5322 (replacing Section 3.6.2 Originator Fields and updating Section 3.6.6 Resent Fields) to permit RFC 5322 `<group>` syntax in `From:` and `Sender:` header fields.

Historically (since RFC 822), `From:` required at least one usable `<mailbox>` address so recipients could send replies. RFC 6854 relaxes the grammar primarily to accommodate two narrow cases:

- **Empty groups for non-replyable automated systems** (e.g., `From: Automated System:;`), where no usable reply mailbox exists.
- **Internationalized email downgrading** (paired with RFC 6857 / RFC 6530), allowing legacy clients that cannot reply to non-ASCII addresses to still display originator context cleanly.

## 2. Normative Requirements and Invariants

RFC 6854 explicitly treats the syntax change as narrow permission rather than general encouragement:

- **Multi-mailbox `Sender:` invariant (Section 2.1)**: If `From:` contains more than one mailbox specification (counting all mailboxes nested inside any groups), `Sender:` containing a single address MUST appear in the message.
- **Single-mailbox `Sender:` cap (Section 2.1)**: If `Sender:` itself uses group syntax, the group MUST NOT contain more than one mailbox.
- **Authorship rule (Section 2.1)**: In all cases, `From:` SHOULD NOT contain any mailbox that does not belong to the author(s) of the message.
- **Applicability restriction (Section 2.1 & Section 3)**: `From:` and `Sender:` SHOULD NOT use group syntax in general (preferring `mailbox-list` for `From:` and `mailbox` for `Sender:`), and user agents SHOULD NOT permit groups in those fields for ordinary outgoing messages.

## 3. Message-Parser & Mail-Policy Takeaways

1. **Tolerant Parsing, Strict Emission**: Email parsers must accept `<group>` (including empty groups like `Automated System:;`) in `From:`, `Sender:`, and `Resent-From:`/`Resent-Sender:`, while outbound mail composers should continue emitting standard `mailbox-list` / `mailbox` syntax by default.
2. **Flattened Mailbox Counting**: Validation of the `Sender:` presence rule must count mailboxes _recursively across group members_, not just top-level comma-separated tokens.
3. **Reply-Path Guardrails**: Automated reply builders must handle zero-mailbox empty groups in `From:` gracefully rather than crashing or constructing malformed recipient addresses.
