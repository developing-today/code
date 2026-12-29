# IETF RFC 4731: IMAP4 Extension to SEARCH Command (`ESEARCH`)

- **Track / Cells**: Track E (`E823-E825`)
- **Batch**: `21513-b623`
- **Primary Sources**:
  - [RFC 4731: IMAP4 Extension to SEARCH Command for Controlling What Kind of Information Is Returned](https://www.rfc-editor.org/info/rfc4731/)
  - [IETF IMAP Extensions Suggestions](https://www.ietf.org/archive/id/draft-ietf-mailmaint-imap-extensions-suggestions-01.html)

## Overview

Published in November 2006 by A. Melnikov and D. Cridland (Standards Track, updated by RFC 9394), RFC 4731 defines the `ESEARCH` IMAP4 capability. It extends the base RFC 3501 `SEARCH` and `UID SEARCH` commands with a `RETURN (...)` clause so clients can request compact summary results -- such as minimum match, maximum match, match count, or compressed sequence-set ranges -- instead of receiving a potentially huge space-separated list of every matching sequence number or UID.

## Capability Advertisement and Result Options

A server supporting RFC 4731 advertises `ESEARCH` in its `CAPABILITY` response (registered in the IANA IMAP4 Capabilities Registry). Clients supply `RETURN (...)` options immediately before the search program:

- **`MIN`**: Returns the lowest message sequence number or UID matching the criteria. If no messages match, the server MUST omit `MIN` from the `ESEARCH` response while still sending the `ESEARCH` response itself.
- **`MAX`**: Returns the highest message sequence number or UID matching the criteria. As with `MIN`, when there are zero matches, the server MUST omit `MAX` from the `ESEARCH` response yet still emit the `ESEARCH` response.
- **`ALL`**: Returns all matching message numbers or UIDs encoded as a compact IMAP sequence-set (e.g., `1:100,105`) rather than an expanded space-delimited list.
- **`COUNT`**: Returns the total number of matching messages, enabling server-side count queries without transmitting message identifiers.

## Protocol Interactions and Wire Format

1. **Correlated responses**: The untagged `ESEARCH` response includes a `(TAG "...")` correlator tying the result back to the specific `SEARCH` or `UID SEARCH` command, plus an optional `UID` indicator when invoked via `UID SEARCH`.
2. **CONDSTORE interaction**: Section 3.2 specifies interaction with `CONDSTORE` (mod-sequence tracking), ensuring `MODSEQ` return data integrates cleanly into the `ESEARCH` response payload.
3. **Adoption and evolution**: `ESEARCH` is required by IMAP4rev2 and extended by subsequent specifications including RFC 7377 (`MULTISEARCH`) and RFC 9394 (`PARTIAL` paged `SEARCH` and `FETCH`).

## Relevance to `developing-today/code`

Provides a concise reference for compact IMAP search result encoding, zero-match omission rules, and command-tag correlation in mail-sync and protocol parser implementations.
