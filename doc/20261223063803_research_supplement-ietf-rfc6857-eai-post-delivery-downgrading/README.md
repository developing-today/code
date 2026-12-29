# IETF RFC 6857: Post-Delivery Message Downgrading for Internationalized Email Messages

## Scope and Context

- **Batch / Track**: `21513-b572` / Track C (`C760-C762`)
- **Primary Specification**: [IETF RFC 6857: Post-Delivery Message Downgrading for Internationalized Email Messages](https://www.rfc-editor.org/info/rfc6857/) (K. Fujiwara, EAI WG, March 2013, Standards Track)

## Purpose

RFC 6857 defines deterministic conversion rules enabling POP and IMAP servers to deliver internationalized email messages (`RFC 6532`) to legacy POP/IMAP clients that cannot parse UTF-8 headers. The transformation produces ASCII-only header fields while preserving original internationalized information so recipients can recognize that the message was originally internationalized.

## ABNF Element Downgrading Rules (Section 3.1)

RFC 6857 rewrites non-ASCII header constructs element by element:

1. **Unstructured, Word, Comment, and Display-Name**: Encoded into ASCII using `RFC 2047` UTF-8 encoded-word syntax.
2. **MIME Parameter `<value>`**: Encoded per `RFC 2231` with charset `UTF-8` and empty language tag (removing `<CFWS>` outside `DQUOTE` for `<quoted-string>` values first).
3. **Domains**: Non-ASCII U-labels in `<domain>` elements are rewritten to ASCII A-labels per IDNA (`RFC 5891`).
4. **Groups (`<group>`)**: If any `<mailbox>` in a group has a non-ASCII `<local-part>`, the group is rewritten as `display-name " " ENCODED_WORD " :;"`; if only domains are non-ASCII, domains are converted to A-labels.
5. **DSN Addresses**: Non-ASCII delivery status notification addresses are converted to `utf-8-addr-xtext` (`RFC 6533`) with comment downgrading, falling back to header encapsulation for unrecognized address types.

## `Downgraded-` Header Encapsulation (Section 3.1.10)

Encapsulation is permitted for `Message-ID:`, `In-Reply-To:`, `References:`, `Original-Recipient:`, and `Final-Recipient:`:

1. Create a new header named `Downgraded-<Original-Field-Name>` holding the original field value.
2. Treat the value as unstructured and apply `RFC 2047` encoded-word encoding so it is strictly ASCII.
3. Remove the original non-ASCII header field.

## Operational and Security Notes

- **UTF-8 Outside Top-Level Headers**: Even after downgrading makes top-level headers strictly ASCII, MIME-encapsulated headers and message body parts may still contain UTF-8 bytes; parsers must not assume the entire body is 7-bit ASCII.
- **No Automated Up-Conversion**: RFC 6857 defines no mandated up-conversion mechanism; internationalized clients may inspect `Downgraded-` fields for display or reply context when supported.
