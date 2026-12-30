# Research Supplement: RFC 7889 -- The IMAP `APPENDLIMIT` Extension

- **Batch**: `21513-b444` (`code-producer-seat`)
- **Cells**: `C589-C591` (Track C -- IMAP / Messaging Protocol Specifications)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [RFC 7889: The IMAP APPENDLIMIT Extension](https://www.rfc-editor.org/info/rfc7889/) (J. SrimushnamBoovaraghamoorthy and N. Bisht; IETF ART Area / IMAPAPND WG; Proposed Standard, May 2016; DOI `10.17487/RFC7889`)

## 1. Problem Statement

IMAP servers frequently enforce maximum message upload sizes on `APPEND`, but without `APPENDLIMIT`, clients cannot discover those limits ahead of time and waste bandwidth attempting oversized uploads that subsequently fail. RFC 7889 registers the `APPENDLIMIT` capability in the IANA IMAP Capabilities registry so servers can advertise both server-wide and per-mailbox maximum upload limits.

## 2. Advertisement and Query Mechanics

- **Global `CAPABILITY` Advertisement**: A server may advertise `APPENDLIMIT=<number>` in its `CAPABILITY` response when a uniform upload limit applies across mailboxes, enabling clients to fail fast before initiating `APPEND`.
- **Mailbox-Specific `APPENDLIMIT`**: When limits vary by mailbox (and therefore are not advertised as a single number in `CAPABILITY`), clients query the `APPENDLIMIT` status data item via:
  - `LIST` with the `STATUS` return option (where supported), or
  - the `STATUS` command directly.
  - The server MUST recognize the `APPENDLIMIT` attribute and emit the corresponding `STATUS` response for each matching mailbox.
- **Fast Evaluation**: Computing `APPENDLIMIT` is intended to be fast and does not need to evaluate dynamic ACLs or real-time quota consumption.

## 3. Rejection Semantics (`TOOBIG`)

When a client uploads a message exceeding the maximum upload size configured for the target mailbox, the server **SHALL** reject the `APPEND` command with a tagged `NO` response carrying the **`TOOBIG`** response code.

## 4. Verification & Design Takeaways for Spec-Gen

- IMAP client state machines should check global `APPENDLIMIT=<N>` first, fall back to `LIST ... RETURN (STATUS (APPENDLIMIT))` or `STATUS <mailbox> (APPENDLIMIT)` when bare `APPENDLIMIT` is advertised, and treat `TOOBIG` as a permanent non-retryable rejection for that payload size.
- Pairs directly with RFC 7888 (`LITERAL+` / `LITERAL-`): knowing `APPENDLIMIT` ahead of time prevents wasted non-synchronizing literal transmissions on oversized messages.
