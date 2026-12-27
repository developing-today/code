# RFC 9755: IMAP Support for UTF-8

## Metadata

- **Specification**: IETF RFC 9755 (Proposed Standard, Internet Standards Track)
- **Publication Date**: March 2025
- **Authors**: P. Resnick, J. Yao, A. Gulbrandsen
- **Working Group / Area**: Email mailstore and eXtensions To Revise or Amend (EXTRA) / Applications and Real-Time Area (ART)
- **Publication Stream**: IETF
- **Obsoletes**: RFC 6855 (which replaced experimental RFC 5738)
- **DOI**: `10.17487/RFC9755`
- **Canonical Reference**: https://www.rfc-editor.org/info/rfc9755/
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

RFC 9755 extends IMAP4rev1 (RFC 3501) as part of the Email Address Internationalization (EAI) framework (RFC 6530, RFC 6532) to support UTF-8 (RFC 3629) in internationalized message headers, mailbox names, and IMAP quoted-strings.

- **Scope Boundary**: RFC 9755 replaces RFC 6855 for IMAP4rev1. It does **not** extend IMAP4rev2 (RFC 9051), because IMAP4rev2 already incorporates all functionality defined here.
- **Changes Since RFC 6855 (Appendix B)**:
  1. Removes the `APPEND` `UTF8` data item so `APPEND` syntax matches IMAP4rev2 (RFC 9051) and clients can share code across IMAP4rev1 and IMAP4rev2.
  2. Extends the `FETCH BODYSTRUCTURE` `media-message` ABNF to align with RFC 9051 for `message/global`, making IMAP4rev2-style handling optional for IMAP4rev1 servers while requiring clients to accept both forms.

Requirement keywords follow BCP 14 (RFC 2119, RFC 8174).

## 2. `UTF8=ACCEPT` Capability and Quoted-String Syntax (Section 3)

- **Capability Semantics**: Advertising `UTF8=ACCEPT` (or `UTF8=ONLY`, which implies `UTF8=ACCEPT`) indicates the server can `SELECT`/`EXAMINE` mailboxes containing internationalized messages and return UTF-8 in `LIST`, `LSUB`, `NAMESPACE` (RFC 2342), and `ACL` (RFC 4314) responses.
- **Client Activation**: Clients MUST send `ENABLE UTF8=ACCEPT` (RFC 5161) in the authenticated state before using UTF-8 quoted-strings or expecting UTF-8 responses. Servers MUST NOT send UTF-8 in quoted-strings until the client has enabled `UTF8=ACCEPT`.
- **Extended ABNF (RFC 5234)**:

```abnf
quoted       =/ DQUOTE *uQUOTED-CHAR DQUOTE
uQUOTED-CHAR  = QUOTED-CHAR / UTF8-2 / UTF8-3 / UTF8-4
UTF8-2        = <Defined in Section 4 of RFC 3629>
UTF8-3        = <Defined in Section 4 of RFC 3629>
UTF8-4        = <Defined in Section 4 of RFC 3629>
```

- **Invalid UTF-8 Rejection**: Servers MUST reject with `BAD` any client quoted-string containing high-bit octet sequences that fail RFC 3629 UTF-8 syntax.
- **Mailbox Names**: Supporting servers SHOULD accept UTF-8 mailbox names (and MUST do so, converting internally, if they support RFC 3501 Section 5.1.3 modified UTF-7). Mailbox names MUST comply with Net-Unicode (RFC 5198 Section 2) and MUST NOT contain control characters (`U+0000`-`U+001F`, `U+0080`-`U+009F`), DEL (`U+007F`), line separator (`U+2028`), or paragraph separator (`U+2029`).
- **Charset Conflicts**: After `ENABLE UTF8=ACCEPT`, clients MUST NOT pass a charset parameter to `SEARCH` (or extensions with optional charset such as `MULTISEARCH`); servers SHOULD reject such commands with `BAD`. For commands with a mandatory charset (`SORT`, `THREAD`), servers SHOULD reject any charset other than `UTF-8` with `BAD`.

## 3. Command-Specific Rules

### 3.1 `APPEND` Command (Section 4)

- Servers supporting `UTF8=ACCEPT` accept UTF-8 headers in `APPEND` message arguments once enabled.
- If the client has **not** issued `ENABLE UTF8=ACCEPT`, a `UTF8=ACCEPT`-capable server MUST reject with `NO` any `APPEND` containing 8-bit characters in message header fields.

### 3.2 `LOGIN` vs. `AUTHENTICATE` (Section 5)

- RFC 9755 does **not** extend `LOGIN` (RFC 3501) for UTF-8 usernames or passwords.
- Clients needing UTF-8 credentials MUST use `AUTHENTICATE` (subject to the server's underlying identity/provisioning system).

### 3.3 `FETCH BODYSTRUCTURE` and `message/global` (Section 6)

- RFC 9755 extends the `media-message` ABNF production to match RFC 9051 Section 7.5.2:

```abnf
media-message = DQUOTE "MESSAGE" DQUOTE SP DQUOTE ("RFC822" / "GLOBAL") DQUOTE
```

- Under IMAP4rev1 + `ENABLE UTF8=ACCEPT`, servers MAY treat `message/global` (RFC 6532) either like `message/rfc822` (RFC 9051 style) or per RFC 3501; clients MUST accept both forms. Under IMAP4rev2 + `UTF8=ACCEPT`, servers MUST follow RFC 9051.

## 4. `UTF8=ONLY` Capability (Section 7)

- Indicates the server supports `UTF8=ACCEPT`, requires UTF-8 support from clients, emits UTF-8 in quoted-strings, and rejects modified UTF-7 mailbox names.
- Servers advertising `UTF8=ONLY` reject with `NO [CANNOT]` (RFC 5530) any command requiring UTF-8 support issued prior to `ENABLE UTF8=ACCEPT`.
- A server capability string advertises at most one of `UTF8=ACCEPT` or `UTF8=ONLY`, never both. Clients ALWAYS send `ENABLE UTF8=ACCEPT` -- never `ENABLE UTF8=ONLY`.

## 5. Legacy Clients and UTF-8 Mailstores (Sections 8 and 9)

- Servers operating UTF-8 header mailstores that allow mailbox selection without `ENABLE UTF8=ACCEPT` remain responsible for transmitting RFC 3501 / RFC 5322-compliant wire headers to legacy clients.
- Options for SMTPUTF8 messages accessed by non-UTF-8 clients include hiding them, issuing notifications, or synthesizing surrogate ("downgraded") messages. Servers performing downgrading SHOULD use RFC 6857 or RFC 6858.
- **Operational Hazards**: Surrogates typically break digital signatures over original headers/content and complicate `UIDVALIDITY` consistency across mixed clients. A client upgraded from non-`UTF8=ACCEPT` to `UTF8=ACCEPT` MUST discard its local cache of previously downloaded messages to guard against shared `UIDVALIDITY`.

## 6. IANA Considerations (Section 10)

IANA updated references in the **IMAP Capabilities** registry from RFC 6855 to RFC 9755 for:

- `UTF8=ACCEPT`
- `UTF8=ONLY`
- `UTF8=ALL` (OBSOLETE)
- `UTF8=APPEND` (OBSOLETE)
- `UTF8=USER` (OBSOLETE)

## 7. Security Considerations (Section 11)

- UTF-8 (RFC 3629) and PRECIS Usernames and Passwords (RFC 8265) security considerations apply, especially to internationalized credentials.
- Mixed-client access (legacy vs. UTF-8-enabled clients, or IMAP alongside POP/webmail) introduces signature verification failures and cache/UIDVALIDITY mismatch risks (Section 8).

## 8. Conformance Checklist

- [ ] Advertise at most one of `UTF8=ACCEPT` or `UTF8=ONLY`; require `ENABLE UTF8=ACCEPT` in authenticated state.
- [ ] Reject malformed UTF-8 in quoted-strings with `BAD` and reject 8-bit `APPEND` headers prior to `ENABLE UTF8=ACCEPT` with `NO`.
- [ ] Enforce Net-Unicode and forbidden control/separator code point checks on UTF-8 mailbox names.
- [ ] Use `AUTHENTICATE` (never `LOGIN`) for UTF-8 credentials, and handle both `message/global` `BODYSTRUCTURE` encodings in clients.
