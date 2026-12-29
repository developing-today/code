# Research Supplement: IETF RFC 3502 -- IMAP MULTIAPPEND Extension

- **Track / Slice**: Track C (C640-C642)
- **Batch**: `21513-b482` (`code-producer-seat`)
- **Base Commit**: `716d6602fc3ade8bf8dd78af058a68f823f85df3`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: M. Crispin, _Internet Message Access Protocol (IMAP) - MULTIAPPEND Extension_, IETF RFC 3502, Standards Track, March 2003, DOI `10.17487/RFC3502` ([RFC Editor](https://www.rfc-editor.org/info/rfc3502/)); related interactions in RFC 7888 ([hjp RFC 7888](https://www.hjp.at/doc/rfc/rfc7888.html)) and RFC 9738 ([RFC Editor RFC 9738](https://www.rfc-editor.org/info/rfc9738/))

## 1. Capability and Extended `APPEND` Syntax

Base IMAP4rev1 (`RFC 3501`) allows a client to upload only one message per `APPEND` command. When migrating folders or uploading batches of messages, issuing one `APPEND` per message incurs repeated round trips and prevents atomic batch delivery.

RFC 3502 defines the `MULTIAPPEND` capability. When a server advertises `MULTIAPPEND` in its `CAPABILITY` response, the `APPEND` command is extended to accept one or more message-data tuples (`[flag-list] [date-time] literal`) within a single command invocation.

## 2. Atomicity and Failure Semantics

The central protocol guarantee of RFC 3502 is **all-or-nothing atomicity**:

1. **Atomic commit**: A `MULTIAPPEND` `APPEND` operation is atomic -- either **all** messages in the command are appended to the target mailbox, or **no** messages are appended.
2. **Zero-length literal cancellation**: If a client supplies a zero-length message literal (`{0}` / `{0+}`) during a `MULTIAPPEND` sequence, it signals cancellation of the entire `APPEND` command, and the server responds with a tagged `NO` without committing any preceding messages from that command.
3. **Non-existent mailbox (`TRYCREATE`)**: If the destination mailbox does not exist, the server rejects the command with a tagged `NO` prefixed by the `[TRYCREATE]` response code, matching base IMAP `APPEND` error reporting while preserving atomicity.
4. **No partial-upload leakage**: Other sessions observing the mailbox must not see a half-committed batch if the connection drops or an error occurs mid-command.

## 3. Interactions with Companion IMAP Extensions

| Companion Extension         | RFC                 | Interaction with `MULTIAPPEND` (RFC 3502)                                                                                                                                                                                          |
| --------------------------- | ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`LITERAL+` / `LITERAL-`** | RFC 2088 / RFC 7888 | Allows non-synchronizing literals (`{n+}`) inside `MULTIAPPEND` so the client can stream multiple messages without waiting for a `+` continuation response before each literal (subject to the 4096-octet limit under `LITERAL-`). |
| **`UIDPLUS`**               | RFC 4315            | Enables returning `APPENDUID` with a UID sequence set covering all messages appended by the single atomic `MULTIAPPEND` command.                                                                                                   |
| **`MESSAGELIMIT`**          | RFC 9738            | Reaffirms that `MULTIAPPEND` `APPEND` remains atomic under per-command message limits: exceeding the limit rejects the batch with zero messages appended.                                                                          |

## 4. Protocol Engineering Takeaways

For batch-ingest or mail-sync protocol adapters:

1. **Stage before commit**: Servers implementing `MULTIAPPEND` must buffer or transactionally stage incoming message literals until the full command completes and passes validation before making any message visible in the target mailbox.
2. **Respect server capability gating**: Clients must not send multiple message tuples in `APPEND` unless `MULTIAPPEND` is explicitly advertised, and must only use non-synchronizing literals when `LITERAL+` or `LITERAL-` is advertised.
3. **Handle client-initiated abort cleanly**: Supporting zero-length literal abort allows clients to cancel a multi-message upload mid-stream (for example, if a local read fails on message 3 of 10) without leaving orphaned duplicates on the server.
