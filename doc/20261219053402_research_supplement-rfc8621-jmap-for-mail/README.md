# Research Supplement: RFC 8621 -- JMAP for Mail (C505-C507)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b381` / `C505-C507` (Track C)
- **Primary Sources**:
  - N. Jenkins and C. Newman, _The JSON Meta Application Protocol (JMAP) for Mail_, RFC 8621 (Proposed Standard, August 2019): https://www.rfc-editor.org/info/rfc8621/
  - IETF JMAP Working Group Documents: https://datatracker.ietf.org/group/jmap/

## 1. Capability URIs and Core Data Types

Built atop JMAP Core (RFC 8620), RFC 8621 defines mail-specific capabilities including `urn:ietf:params:jmap:mail`, which exposes four primary data types and their standard JMAP methods:

- **`Mailbox`**: Analogous to IMAP folders or labels, identified by an immutable server-set `id` and user-visible `name`. Two sibling Mailboxes MUST NOT share both the same parent and the same name. `Mailbox/query` extends RFC 8620 `/query` with `sortAsTree: Boolean` (default `false`) so ancestors always sort ahead of descendants.
- **`Email` & `Thread`**: Each `Email` carries an immutable server-set `id` (distinct from the RFC 5322 `Message-ID` header), an immutable `threadId`, and `mailboxIds: Id[Boolean]`. For IMAP interoperability, every stored `Email` MUST belong to at least one `Mailbox` until destroyed, and moving an `Email` between Mailboxes does **not** change its `id`.
- **`SearchSnippet`**: Highlights matching text snippets for email search results.

## 2. Permissions and Battery-Conscious Push (`EmailDelivery`)

- **IMAP ACL Mapping**: `Mailbox.myRights` maps fine-grained mail actions directly to IMAP ACLs (for example, `mayAddItems` -> `i`, `maySetKeywords` for non-`$seen` keywords across **all** Mailboxes containing an Email -> `w`, `mayCreateChild` -> `k`).
- **`EmailDelivery` Push Type**: Mobile and battery-constrained clients can subscribe to `StateChange` notifications for `EmailDelivery` rather than `Email`, waking up immediately only when new mail arrives while deferring sync of user-initiated flag/folder edits.

## 3. Architecture and Verification Notes

- Treat JMAP `Email.id` as opaque and immutable across Mailbox moves rather than keying local caches on `(mailboxId, uid)` pairs as in legacy IMAP clients.
- Enforce the multi-mailbox keyword invariant when modifying non-`$seen` keywords: a client must hold `maySetKeywords` on every Mailbox listed in `Email.mailboxIds`.
  - N. Jenkins and C. Newman, _The JSON Meta Application Protocol (JMAP) for Mail_, RFC 8621 (Proposed Standard, August 2019): https://www.rfc-editor.org/info/rfc8621/
