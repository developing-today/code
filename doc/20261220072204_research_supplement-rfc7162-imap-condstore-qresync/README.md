# Research Supplement: RFC 7162 -- IMAP `CONDSTORE` and `QRESYNC` Extensions

- **Batch / Track**: `21513-b448` / Track C (`C595-C597`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: A. Melnikov, D. Cridland, _IMAP Extensions: Quick Flag Changes Resynchronization (CONDSTORE) and Quick Mailbox Resynchronization (QRESYNC)_, RFC 7162 (Standards Track, May 2014), `https://www.rfc-editor.org/info/rfc7162/`

## 1. Purpose and Mod-Sequence Foundation

RFC 7162 consolidates and updates `CONDSTORE` (originally RFC 4551) and `QRESYNC` (originally RFC 5162) so disconnected and multi-client IMAP users can synchronize flag changes and expunges quickly without fetching full mailbox state on every reconnect.

- **63-bit Mod-Sequence**: A `CONDSTORE`-capable server MUST associate a positive unsigned 63-bit modification sequence (`mod-sequence`) with every message, updating it whenever message metadata (system/user flags, keywords, or annotations) changes.

## 2. `CONDSTORE` Protocol Additions

RFC 7162 specifies the following `CONDSTORE` extensions to base IMAP4:

- **`UNCHANGEDSINCE` `STORE` modifier**: Performs optimistic concurrency control on flag updates; messages modified since the supplied mod-sequence are reported via the `MODIFIED` response code in `OK` (or `NO`).
- **`MODSEQ` `FETCH` item & `CHANGEDSINCE` `FETCH` modifier**: Enables clients to retrieve only messages whose metadata changed after a known mod-sequence watermark.
- **`MODSEQ` `SEARCH` criterion & extended `SEARCH`/`ESEARCH` responses**: Allows server-side filtering by modification sequence and returns the highest matching mod-sequence.
- **`HIGHESTMODSEQ` and `NOMODSEQ` responses**: Returned as untagged `OK` responses on `SELECT`/`EXAMINE` (with the optional `CONDSTORE` parameter) and via `STATUS (... HIGHESTMODSEQ)`.

## 3. `QRESYNC` Quick Mailbox Resynchronization

- **Closing the Expunge Gap**: Clients implementing `CONDSTORE` alone still incur an extra round trip to detect expunged messages when no remaining messages changed flags. `QRESYNC` eliminates this round trip and is strongly recommended alongside `CONDSTORE`.
- **`SELECT`/`EXAMINE` `QRESYNC` Parameter**: Clients present their last known `UIDVALIDITY`, `HIGHESTMODSEQ`, and optional known UID set/sequence mapping during `SELECT`/`EXAMINE`, allowing the server to stream flag updates and `VANISHED (EARLIER)` UID ranges immediately.
- **`VANISHED` `UID FETCH` Modifier**: Reports expunged UIDs concisely rather than individual sequence-number `EXPUNGE` responses.
- **Activation**: Clients explicitly enable `QRESYNC` (which implies `CONDSTORE`) via `ENABLE QRESYNC` (receiving `* ENABLED CONDSTORE QRESYNC`).

## 4. Specification and Sync-Engine Relevance

- **Optimistic Multi-Client Coordination**: `UNCHANGEDSINCE` + `MODIFIED` prevents silent lost updates when two clients concurrently alter flags on the same message.
- **Bandwidth and Latency Reduction**: Persisting `(UIDVALIDITY, HIGHESTMODSEQ)` per mailbox enables single-round-trip delta sync on reconnect, reducing mobile and multi-device sync overhead.
