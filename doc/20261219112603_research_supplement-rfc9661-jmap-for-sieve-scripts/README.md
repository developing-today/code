# Research Supplement: RFC 9661 JMAP for Sieve Scripts

- **Batch**: `21513-b392` (Track C, cells `C520-C522`)
- **Primary Source**: K. Murchison, "The JSON Meta Application Protocol (JMAP) for Sieve Scripts," RFC 9661, September 2024 (<https://www.rfc-editor.org/info/rfc9661/>)

## 1. Capability and Data Model

RFC 9661 extends JMAP (RFC 8620) with the `urn:ietf:params:jmap:sieve` capability and the `SieveScript` data type so clients can search, retrieve, organize, activate, and validate server-side Sieve (RFC 5228) mail-filtering scripts over JMAP instead of ManageSieve.

- **Blob Integration**: `SieveScript` objects reference script source bytes via JMAP blobs (`Can Reference Blobs: Yes`) and participate in JMAP state-change tracking (`Can Use for State Change: Yes`).
- **VacationResponse Interop (Section 4)**: Servers that implement JMAP Mail's `VacationResponse` (RFC 8621 Section 8) as an internal Sieve script must follow explicit visibility and activation compatibility rules so user scripts and autoresponders do not silently clobber each other.

## 2. Registered SetError Codes

RFC 9661 registers two Sieve-specific JMAP `SetError` types (Section 6.3):

- **`invalidSieve`**: Returned when a script violates RFC 5228 Sieve grammar or lists an unsupported extension in its `require` statement(s).
- **`sieveIsActive`**: Returned when a client attempts to destroy the currently active `SieveScript` without deactivating or replacing it first.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9661 URL resolves.
