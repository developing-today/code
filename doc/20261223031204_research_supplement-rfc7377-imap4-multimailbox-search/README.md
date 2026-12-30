# RFC 7377: IMAP4 Multimailbox SEARCH Extension (MULTISEARCH)

- **Story**: developing-today/code #21513 (Refs #18437, Refs #20785)
- **Batch**: `21513-b565` (`code-producer-seat`)
- **Cells**: `C751`, `C752`, `C753`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`; awaiting integrator source verification and landing)

## Overview

RFC 7377 (_"IMAP4 Multimailbox SEARCH Extension"_, authored by Barry Leiba and Alexey Melnikov, published October 2014 as a Proposed Standard, obsoleting Experimental RFC 6237) extends IMAP4 (RFC 3501) with the **`ESEARCH`** command and the **`MULTISEARCH`** capability, allowing clients to search across multiple mailboxes in a single command without repeatedly issuing `SELECT` and `SEARCH`.

## The `ESEARCH` Command & Correlators

- **Valid States**: `ESEARCH` is valid in both the Authenticated (`command-auth`) and Selected (`command-select`) IMAP states, updating the RFC 3501 ABNF grammar.
- **Per-Mailbox Correlators**: Because a single `ESEARCH` command can return results from multiple mailboxes, each `ESEARCH` response carries a structured correlator (`one-correlator`) containing `TAG`, `MAILBOX`, and `UIDVALIDITY` (each appearing at most once) so the client can unambiguously associate returned UIDs or sequence sets with the exact mailbox and UID validity epoch.
- **Windowed Searching**: Clients can search ranges (e.g., `UID ESEARCH FROM "frobozz" 101:200`) to paginate across large mailboxes without triggering errors when a mailbox has fewer messages than the requested upper bound.

## Source Options & Access Control

- **Mailbox Specifiers**: Source options reuse the `filter-mailboxes` ABNF from IMAP `NOTIFY` (RFC 5465) with two notable adjustments:
  - The `"selected-delayed"` specifier is explicitly forbidden (`filter-mailboxes-selected = "selected"`).
  - Adds the `"subtree-one"` selector (`filter-mailboxes-other =/ ("subtree-one" SP one-or-more-mailbox)`) to search a mailbox and its immediate children without traversing the entire hierarchy.
- **Authorization Filtering**: Mailboxes matching the source filter for which the authenticated user lacks sufficient access rights MUST be silently ignored; servers MUST NOT emit `ESEARCH` responses for unauthorized mailboxes.
- **Scope Options Extensibility**: Defines `scope-option` / `scope-options` ABNF hooks (with no options defined in RFC 7377 itself) to allow future extensions.

## Operational & Security Considerations

- **Server-Side Volume Limits**: Because a single `ESEARCH` request can fan out across many mailboxes, servers may enforce resource limits and optimize indexing/search execution across mailboxes.
- **Standards Track Evolution**: Compared to RFC 6237, RFC 7377 promotes `MULTISEARCH` to the IETF Standards Track, updates the IANA IMAP Capabilities Registry reference for `MULTISEARCH`, and clarifies handling of duplicate mailboxes in source filters.

## Primary Sources

- [RFC Editor: RFC 7377 -- IMAP4 Multimailbox SEARCH Extension](https://www.rfc-editor.org/info/rfc7377/)
- [RFC Editor: RFCs about IMAP](https://www.rfc-editor.org/subjects/imap/)
