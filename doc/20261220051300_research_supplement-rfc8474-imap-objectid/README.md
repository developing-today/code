# Research Supplement: IETF RFC 8474 -- IMAP Extension for Object Identifiers (`OBJECTID`)

- **Batch**: `21513-b428` (`code-producer-seat`)
- **Track / Cells**: Track C (`C568-C570`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - RFC 8474 (B. Gondwana, September 2018, Standards Track, EXTRA WG, DOI: `10.17487/RFC8474`): https://www.rfc-editor.org/info/rfc8474/

## 1. Purpose and Capability Signaling

RFC 8474 introduces stable, server-allocated object identifiers to IMAP4rev1 so clients can track mailboxes, identical messages across folders, and conversation threads without relying solely on mutable mailbox names or per-mailbox UIDs. The data model is intentionally aligned with JMAP for Mail (`JMAP-MAIL`).

- **Capability**: Supporting servers MUST advertise `OBJECTID` in the `CAPABILITY` response.
- **Case Sensitivity**: IMAP protocol keywords remain case-insensitive, whereas `ObjectID` values themselves are **case-sensitive**.

## 2. The Three Identifiers

1. **`MAILBOXID` (Section 4)**:
   - Server-allocated unique identifier for a mailbox.
   - A server MUST return the same `MAILBOXID` for a mailbox with the same name and `UIDVALIDITY`, and MUST NOT report the same `MAILBOXID` for two mailboxes simultaneously.
   - Surfaced via a new response code on `CREATE`, an untagged `OK [MAILBOXID (<objectid>)]` response on `SELECT` and `EXAMINE`, and a new `STATUS` attribute.
2. **`EMAILID` (Section 5.1)**:
   - Identifies the **immutable content** of a message across copies/moves between mailboxes.
   - Because `EMAILID` identifies content rather than per-mailbox metadata, two message instances sharing an `EMAILID` can carry different flags/keywords.
   - RFC 8474 does not define `STORE` by `EMAILID`.
3. **`THREADID` (Section 5.2)**:
   - Correlator grouping related messages into a conversation thread.
   - Servers that do not implement threading return `NIL` for all `THREADID` requests.

## 3. Command Extensions and Security Considerations

- **FETCH / UID FETCH (Section 5.3)**: Adds `EMAILID` and `THREADID` message data items.
- **SEARCH (Section 6)**: Adds `EMAILID` and `THREADID` search filter criteria.
- **Security (Section 11)**: Servers handling highly sensitive data should avoid predictable or information-leaking ID schemes in case object IDs are disclosed to unauthorized clients.

## 4. Verification Checklist (Integrator)

- Confirm the RFC Editor URL above resolves cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.
