# Research Supplement: RFC 6851 -- IMAP MOVE Extension

- **Batch / Track**: `21513-b446` / Track C (`C592-C594`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: A. Gulbrandsen, N. Freed (Ed.), _Internet Message Access Protocol (IMAP) - MOVE Extension_, RFC 6851 (IETF APP Area / IMAPMOVE WG, Standards Track, January 2013), DOI `10.17487/RFC6851`, `https://www.rfc-editor.org/info/rfc6851/`

## 1. Purpose and Capability

Prior to RFC 6851, moving messages between IMAP mailboxes required a three-step client sequence: `COPY` to the destination mailbox, `STORE +FLAGS.SILENT (\Deleted)` on the source messages, and `EXPUNGE` (or `UID EXPUNGE`). That sequence was non-atomic, risked partial failures or duplicate messages, could accidentally expunge unrelated `\Deleted` messages, and could fail under tight mailbox storage quotas.

- **Capability**: `MOVE` (registered in the IANA IMAP4 Capabilities registry).
- **Commands**: `MOVE <sequence-set> <mailbox>` and `UID MOVE <sequence-set> <mailbox>`, valid in the Selected state.
- **Evolution**: The `MOVE` extension defined in RFC 6851 was subsequently incorporated into the base IMAP4rev2 specification (RFC 9051).

## 2. Semantics and Atomicity

- **Single Server-Side Action**: `MOVE` copies the specified messages into the target mailbox (assigning new UIDs there) and removes them from the source mailbox without expunging unrelated messages that merely have the `\Deleted` flag set.
- **Response Ordering**: The server sends untagged `EXPUNGE` (or `VANISHED` when `QRESYNC` is enabled) responses for the removed source messages before the tagged `OK` completion response.
- **Failure Handling**: If the move cannot be completed (for example, nonexistent target mailbox or permission error), the server returns `NO` and avoids leaving half-deleted state wherever the underlying mailstore supports atomic moves.

## 3. Extension Interactions

- **QUOTA (RFC 2087)**: Because `MOVE` removes the message from the source mailbox as part of the same operation, a `MOVE` may succeed in situations where a standalone `COPY` would exceed the user's storage quota.
- **UIDPLUS (RFC 4315)**: When `UIDPLUS` is also supported, the server SHOULD send an untagged `OK` response containing the `COPYUID` response code _before_ the corresponding `EXPUNGE` / `VANISHED` responses, enabling the client to map old source UIDs to new destination UIDs reliably.
- **CONDSTORE / QRESYNC (RFC 4551 / RFC 5162)**: When at least one message is moved and `CONDSTORE` or `QRESYNC` is enabled, the server MUST emit updated `HIGHESTMODSEQ` information so synchronizing clients maintain an accurate modification-sequence watermark.

## 4. Specification and Implementation Relevance

- **Client Sync Integrity**: Relying on `COPYUID` before `EXPUNGE`/`VANISHED` prevents clients from treating moved messages as newly arrived duplicates and preserves local flag/cache associations.
- **Quota-Aware Operations**: Mailstore backends implementing `MOVE` should account for net storage delta (typically zero within the same quota root) rather than requiring 2x temporary headroom.
