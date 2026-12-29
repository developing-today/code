# Research Supplement: RFC 8438 -- IMAP Extension for `STATUS=SIZE`

- **Batch**: `21513-b435` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C577-C579`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc8438/ (S. Bosch; IETF Proposed Standard, EXTRA WG, August 2018, DOI `10.17487/RFC8438`)

## 1. Purpose and Scope

RFC 8438 extends IMAP4rev1 (RFC 3501) with the `STATUS=SIZE` capability (registered in the IANA `IMAP Capabilities` registry) and defines a single new status data item, `SIZE`, for the `STATUS` command and response.

## 2. Protocol Semantics and Example

- **Data Item**: `SIZE` reports the total size of a mailbox in octets (matching the sum of `RFC822.SIZE` across all messages currently in that mailbox).
- **Efficiency Gain**: Before RFC 8438, clients needing a mailbox's total byte size had to `SELECT` or `EXAMINE` the mailbox and `FETCH 1:* (RFC822.SIZE)` to sum every message size client-side. With `STATUS=SIZE`, a single `STATUS` command returns the aggregate directly without changing the selected mailbox:
  ```text
  C: A01 STATUS frop (MESSAGES SIZE UIDNEXT)
  S: * STATUS frop (MESSAGES 8 SIZE 44421 UIDNEXT 242344)
  S: A01 OK STATUS completed
  ```
- **IMAP4rev2 Adoption**: RFC 9051 (IMAP4rev2) incorporates `STATUS=SIZE` into the core protocol specification.

## 3. Operational and Engineering Notes

- **Server Storage Accounting**: Mailstores that maintain cached mailbox size totals (e.g., in index metadata) can serve `STATUS ... (SIZE)` in O(1) time without scanning message files.
- **Quota vs. Mailbox Size**: `STATUS ... (SIZE)` reports the logical octet size of messages in a specific mailbox, which may differ from underlying compressed/deduplicated storage usage reported by IMAP `QUOTA` extensions.

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm RFC 8438 URL resolves and verify the example exchange and IANA capability name against RFC 8438 Sections 3 and 6.
