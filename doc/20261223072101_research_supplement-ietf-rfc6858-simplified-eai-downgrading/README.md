# IETF RFC 6858: Simplified POP and IMAP Downgrading for Internationalized Email

## Scope and Context

- **Batch / Track**: `21513-b573` / Track E (`E760-E762`)
- **Primary Specification**: [IETF RFC 6858: Simplified POP and IMAP Downgrading for Internationalized Email](https://www.rfc-editor.org/info/rfc6858/) (A. Gulbrandsen, EAI WG, March 2013, Proposed Standard)

## Design Philosophy

Whereas `RFC 6857` defines high-fidelity header encapsulation, `RFC 6858` specifies a deliberately simple, rudimentary downgrade path for POP and IMAP servers serving internationalized email to legacy clients. The server stores the original UTF-8 message natively and synthesizes a temporary surrogate message on demand only when a non-UTF-8 client requests it.

## Information Preserved and Lost (Section 2)

1. **Email Addresses (Section 2.1)**: Each non-ASCII address in `From`, `To`, `Cc`, `Bcc`, `Reply-To`, `Sender`, `Resent-*`, and `Return-Path` is replaced with a deliberately invalid address under the reserved `.invalid` top-level domain (`RFC 2606`, such as `<invalid@internationalized-address.invalid>`) whose display-name explains to the user what happened. Addresses in `Received` lines are not rewritten as address headers.
2. **MIME Parameters (Section 2.2)**: Non-ASCII MIME parameters that cannot be represented exactly (such as UTF-8 attachment filenames) are silently removed.
3. **Subject Field (Section 2.3)**: Non-ASCII `Subject:` headers are encoded per `RFC 2047`.
4. **Remaining Header Fields (Section 2.4)**: Any other header field that still cannot be presented to the legacy client is silently excised.

## Protocol-Specific Semantics (Sections 3-4)

- **IMAP (`RFC 3501` relaxation & `DOWNGRADED` response code)**: Relaxes the requirement that `RFC822.SIZE` and `BODY.SIZE[]` report exact byte sizes. Registers the `DOWNGRADED` IMAP response code with IANA so servers can return a UID list of synthesized messages (e.g., `a OK [DOWNGRADED 70,105,108,109] Done`).
- **POP (`RFC 1939`)**: The line count in `TOP` refers to the surrogate message, while `LIST` may report the size of either the native internationalized message or the surrogate.
- **Client Upgrade Cache Hazard**: When a client is later upgraded to support UTF-8, it must invalidate or bypass cached surrogate messages so it fetches the real internationalized message from the server.
