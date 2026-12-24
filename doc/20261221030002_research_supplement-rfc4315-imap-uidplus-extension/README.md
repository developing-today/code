# Research Supplement: RFC 4315 -- Internet Message Access Protocol (IMAP) UIDPLUS Extension

- **Batch**: `21513-b471` (`offset-producer-seat`, Track C, cells `C625-C627`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: M. Crispin, _Internet Message Access Protocol (IMAP) - UIDPLUS extension_, RFC 4315, Standards Track (obsoletes RFC 2359), December 2005 (`https://www.rfc-editor.org/info/rfc4315/`, DOI `https://doi.org/10.17487/RFC4315`)
- **Supporting References**: RFC 3501 (IMAP4rev1), RFC 3502 (MULTIAPPEND), RFC 4234 (ABNF), RFC 9051 (IMAP4rev2, which incorporates UIDPLUS semantics)

## 1. Purpose and Capability Advertisement

RFC 4315 defines the `UIDPLUS` extension to IMAP4rev1 (RFC 3501), obsoleting RFC 2359 with clarified wording and ABNF. Its features are designed primarily for **disconnected-use clients** that maintain a local message cache indexed by `(mailbox, UIDVALIDITY, UID)` and need to synchronize local creations, copies, and deletions without re-downloading messages or expunging messages deleted by other sessions.

An IMAP server advertises support by including the `UIDPLUS` capability token in its `CAPABILITY` response.

## 2. `UID EXPUNGE` Command (Section 2.1)

Base IMAP4rev1 `EXPUNGE` permanently removes **every** message in the selected mailbox carrying the `\Deleted` flag, which is hazardous for disconnected clients or multi-client sessions where another client has marked messages `\Deleted`.

`UIDPLUS` adds `UID EXPUNGE <sequence-set>`:

- Permanently removes only those messages that **both** have a UID in the specified `<sequence-set>` **and** have the `\Deleted` flag set.
- Messages in the `<sequence-set>` without `\Deleted` are left untouched; messages with `\Deleted` outside the `<sequence-set>` are also left untouched.
- As with `EXPUNGE`, the server sends untagged `EXPUNGE` responses (using message sequence numbers, not UIDs) for each removed message.
- Note on UID sets: A UID set in `APPENDUID`/`COPYUID` response codes resembles an IMAP sequence set, except that the `*` wildcard value is **not** permitted in UID sets.

## 3. Response Codes for Disconnected Cache Synchronization (Section 3)

RFC 4315 defines three response codes returned in tagged `OK` or untagged `NO` responses:

1. **`APPENDUID <uidvalidity> <uid-set>`**:
   - Returned in the tagged `OK` response to `APPEND` (including `MULTIAPPEND` per RFC 3502).
   - Gives the destination mailbox's `UIDVALIDITY` and the exact UID (or UID set, in message order for `MULTIAPPEND`) assigned to the appended message(s), allowing the client to bind its local copy immediately without searching or re-fetching.
2. **`COPYUID <uidvalidity> <source-uid-set> <dest-uid-set>`**:
   - Returned in the tagged `OK` response to `COPY` (and `UID COPY`, and later `MOVE`/`UID MOVE` in RFC 6851).
   - Maps each source UID in `<source-uid-set>` to its corresponding newly assigned destination UID in `<dest-uid-set>` (paired in order, equal cardinality) under the destination mailbox's `UIDVALIDITY`.
3. **`UIDNOTSTICKY`**:
   - Returned in an untagged `NO` response to `SELECT` when a legacy mail store cannot guarantee persistent UIDs across sessions.
   - Servers **SHOULD NOT** have `UIDNOTSTICKY` mail stores when designing new stores; when a mailbox is `UIDNOTSTICKY`, the server **MAY** omit `APPENDUID` and `COPYUID` response codes because persistent UID mapping is unavailable.

## 4. Security and Access Control Considerations (Section 5)

- A server **SHOULD NOT** issue `APPENDUID` or `COPYUID` response codes if the authenticated user does not have permission to `SELECT` or `EXAMINE` the target mailbox (for example, write-only dropboxes), because returning `UIDVALIDITY` and assigned UIDs could leak mailbox metadata about message counts or mailbox state.

## 5. Relevance to Specification and Protocol Conformance

For spec-generation and IMAP state-machine verification (`developing-today/code`):

- Assert `UID EXPUNGE` intersects `<sequence-set>` with `\Deleted` strictly and never expunges non-matching `\Deleted` messages.
- Assert `COPYUID` source and destination UID sets have identical expanded cardinality and forbid `*`.
- Assert `APPENDUID`/`COPYUID` suppression for `UIDNOTSTICKY` mailboxes and for mailboxes lacking `SELECT`/`EXAMINE` rights.
