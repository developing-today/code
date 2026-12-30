# Research Supplement: RFC 8514 -- IMAP SAVEDATE Extension

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b426` / Track C / `C565-C567`
- Primary Source: https://www.rfc-editor.org/info/rfc8514/

## Overview

RFC 8514 (S. Bosch; January 2019; Standards Track; EXTRA WG) extends IMAP with
the `SAVEDATE` capability, introducing a per-mailbox message attribute called
the **save date** -- the date and time at which a message was saved into the
mailbox where it currently resides. Unlike `INTERNALDATE` (which typically
preserves original delivery time across `COPY`/`MOVE`), `SAVEDATE` tracks
mailbox residency age, enabling accurate retention and auto-expunge policies
for Trash or Archive folders.

## Protocol Extensions

1. **CAPABILITY Identification (Section 4.1)**:
   - Compliant IMAP servers MUST advertise `SAVEDATE` in the `CAPABILITY`
     response list.
2. **FETCH Command Extension (Section 4.2)**:
   - Defines the `SAVEDATE` message data item for `FETCH` commands and
     responses, returning the timestamp when the message entered the current
     mailbox (or `NIL` if the underlying mailbox storage does not support the
     save date attribute).
3. **SEARCH Command Extension (Section 4.3)**:
   - Extends `SEARCH` with save-date criteria (`SAVEDBEFORE`, `SAVEDON`,
     `SAVEDSINCE`, `SAVEDATESUPPORTED`) so clients can query messages by
     mailbox residency timestamp and test whether the selected mailbox tracks
     save dates.

## Spec-Gen Takeaways

- Keep `INTERNALDATE` (delivery timestamp) and `SAVEDATE` (current-mailbox
  insertion timestamp) strictly distinct in mail-store state machines,
  especially across `COPY` and `MOVE` transitions.
- Handle storage backends that lack save-date tracking cleanly by returning
  `NIL` in `FETCH (SAVEDATE)` and falsifying `SAVEDATESUPPORTED` in `SEARCH`.
