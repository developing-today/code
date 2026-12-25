# Research Supplement: RFC 9394 -- IMAP PARTIAL Extension for Paged SEARCH and FETCH (C550-C552)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track C (`C550-C552`)
- **Primary Source**: [RFC 9394: IMAP PARTIAL Extension for Paged SEARCH and FETCH](https://www.rfc-editor.org/info/rfc9394/) (June 2023, Proposed Standard; A. Melnikov, A. P. Achuthan, V. Nagulakonda, L. Alves)

## Overview

RFC 9394 defines the `PARTIAL` extension to IMAP4rev1 (RFC 3501) and IMAP4rev2 (RFC 9051) using RFC 4466 extensibility rules, allowing clients to page through large `SEARCH` result sets and `FETCH` ranges incrementally. Servers advertise support via the `PARTIAL` capability token, reducing peak memory consumption on both client and server by avoiding unbounded full-mailbox result lists.

## Protocol Semantics and Edge Cases

1. **Positive and Negative Index Ranges**:
   - In `SEARCH RETURN (PARTIAL <range>)`, results are ordered in mailbox order (UID or message sequence number order), with `1` denoting the lowest matching UID (`PARTIAL 1:500`, `PARTIAL 501:1000`).
   - Prepending `-` indexes backward from the highest matching UID (`-1` is the most recent matching message, `-1:-100` fetches the latest 100 matches), enabling servers to optimize reverse-chronological scans without materializing the entire result set.
2. **Mutual Exclusion and Out-of-Bounds Behavior**:
   - A single `SEARCH` command MUST NOT include more than one `PARTIAL` or `ALL` return option (at most one `PARTIAL`, one `ALL`, or neither).
   - If a requested range partially extends past the available result count, the server returns the subset that exists alongside the original range in the `ESEARCH` `PARTIAL` item.
   - If the entire requested range falls outside existing results, the server returns `NIL` in place of the sequence set (for example, `PARTIAL (24000:24500 NIL)`).
3. **Out-of-Order Paging and Dynamic Mailboxes**:
   - Clients may request `PARTIAL` windows in any order and may pair `PARTIAL` with `UPDATE` (RFC 5267) when `CONTEXT=SEARCH` is advertised to receive change notifications while walking a large result set.

## Relevance to `developing-today/code`

- **Bounded Sync and Query Paging (`pkgs/id`)**: Supporting both forward (`1:N`) and reverse (`-1:-N`) windowing with explicit empty-range sentinels (`NIL`) keeps memory bounded on mobile/edge peers while optimizing "latest N" queries.
- **Strict Option Mutual Exclusion**: Rejecting conflicting pagination modifiers (`PARTIAL` vs `ALL`) at parse time prevents ambiguous server-side query plans.

## References

- RFC 9394, "IMAP PARTIAL Extension for Paged SEARCH and FETCH": https://www.rfc-editor.org/info/rfc9394/
