# IETF RFC 4469: Internet Message Access Protocol (IMAP) CATENATE Extension

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track E (`E814-E816`)
- Batch: `21513-b616` (`offset-producer-seat`)

## Overview

IETF RFC 4469 (_Internet Message Access Protocol (IMAP) CATENATE Extension_, P. Resnick, April 2006, Proposed Standard, LEMONADE Working Group) updates IMAP4rev1 (RFC 3501) and MULTIAPPEND (RFC 3502) to enable **server-side message assembly**. Instead of forcing bandwidth-constrained or mobile mail clients to download large existing attachments and re-upload them in full when forwarding or replying with attachments, `CATENATE` extends the IMAP `APPEND` command to build a new message directly on the server from a sequence of client-supplied text literals and IMAP URL references (RFC 2192).

## Protocol Mechanics

1. **Capability Negotiation (`CATENATE`)**:
   - Servers advertise support by including the `CATENATE` capability token (registered in IANA's `imap4-capabilities` registry) in their `CAPABILITY` response.
2. **Extended `APPEND` Command**:
   - Allows an `APPEND` item to specify a `CATENATE (...)` list containing one or more parts, each being either a `TEXT` literal (new headers, MIME boundaries, user-authored body text) or a `URL` referencing an existing message or MIME body part already stored in an accessible IMAP mailbox.
   - Composes cleanly with `MULTIAPPEND` (RFC 3502), `UIDPLUS` (RFC 4315), and SMTP `BURL` (RFC 4468) in the LEMONADE mobile-email profile (RFC 5550) to achieve end-to-end "forward without download."
3. **Failure Response Codes (Section 4)**:
   - When an `APPEND` using `CATENATE` fails with a tagged `NO` response, the server can return structured response codes:
     - **`BADURL`**: Indicates the server failed to resolve or process one of the specified IMAP URLs (for example, invalid mailbox/UID, expunged message, or access denied).
     - **`TOOBIG`**: Indicates the concatenated result would exceed the server's maximum allowed message size limit.

## Engineering & Security Considerations

- **Access Control on URL Dereferencing**: Servers resolving `URL` parts during `CATENATE` must strictly enforce the authenticated user's mailbox ACLs so a client cannot exfiltrate messages from unauthorized mailboxes into its own Drafts/Sent folder.
- **Size Accounting Before Materialization**: Compute or stream-bound total concatenated byte length during `APPEND` assembly and fail early with `TOOBIG` to prevent memory or disk exhaustion from repeated self-referential URL parts.

## Primary Sources

- IETF RFC 4469 -- Internet Message Access Protocol (IMAP) CATENATE Extension (RFC Editor): https://www.rfc-editor.org/info/rfc4469/
