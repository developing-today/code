# IETF RFC 4467: IMAP URLAUTH Extension

- **Primary Source**: [IETF RFC 4467](https://www.rfc-editor.org/info/rfc4467/) -- _Internet Message Access Protocol (IMAP) - URLAUTH Extension_, M. Crispin (May 2006, Proposed Standard; updated by RFC 5092 and RFC 5550)
- **Batch / Track**: `21513-b621` / Track E (`E820-E822`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Motivation

RFC 4467 extends IMAP4rev1 (RFC 3501) and the IMAP URL scheme (RFC 2192, later obsoleted by RFC 5092) with **URLAUTH**: a capability-advertised mechanism allowing a mail client to mint a **URLAUTH-authorized URL** that grants scoped, delegated read access to a specific message or MIME part on an IMAP server (for example, so an SMTP submission server using `BURL` can fetch an attachment directly from the IMAP store without the client re-uploading it).

## 2. Core Authorization Model

1. **Mailbox Access Key**:
   - Each user maintains a table mapping mailboxes to software-generated, unpredictable random keys with **at least 128 bits of entropy**.
   - Rotating or clearing a mailbox access key immediately revokes all previously generated URLAUTH URLs for that mailbox.
2. **Scoped Access Identifiers**:
   - Unlike an unrestricted bearer "pawn ticket", URLAUTH restricts who may redeem a URL to one of four models:
     - `anonymous` (bearer / pawn-ticket access),
     - `authuser` (any authenticated IMAP user),
     - `user+<userid>` (a specific authenticated user only), or
     - `submit+<userid>` (a message submission server acting on behalf of a specific user).
3. **Expiration (`;EXPIRE=<datetime>`)**:
   - Optional expiration timestamp after which the server MUST reject the URL. URLs without `;EXPIRE=` remain valid until revoked via key reset.
4. **URL Token Construction**:
   - Appends `:`, the authorization mechanism name (such as `INTERNAL`), `:`, and the ASCII-encoded hexadecimal MAC/authorization token (e.g., HMAC-based) computed over the rump URL using the mailbox access key.

## 3. Specification and Security Takeaways

- **Server-Side Revocation Without Per-URL State**: Binding token validation to a per-mailbox access key allows stateless token verification while still supporting instant bulk revocation.
- **Least-Privilege Delegation**: Scoping tokens with `submit+<userid>` and short `;EXPIRE=` windows prevents unintended third-party message disclosure if a URL leaks in transit.
