# Research Supplement: RFC 9738 -- IMAP `MESSAGELIMIT` Extension

- **Batch / Cell**: `21513-b419` / Track C (`C556-C558`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [RFC 9738: IMAP MESSAGELIMIT Extension (A. Melnikov, A. P. Achuthan, V. Nagulakonda, L. Alves, March 2025, Experimental)](https://www.rfc-editor.org/info/rfc9738/)

## 1. Motivation and Scope

Large IMAP mailboxes allow clients to issue single commands (`SEARCH`, `FETCH`, `STORE`, `COPY`, `MOVE`, and their `UID` variants, plus `UID EXPUNGE`) covering tens of thousands of messages, risking excessive server CPU, memory, and I/O consumption. RFC 9738 defines the Experimental `MESSAGELIMIT` extension so servers can advertise an explicit per-command message cap `<N>` and report partial-processing progress back to clients in a standardized response code.

## 2. Response Code and Command Semantics

When a command exceeds the server's published limit `<N>`, the server returns the `[MESSAGELIMIT <N> <LastUID>]` response code, where `<LastUID>` is the lowest UID processed in that batch (servers process from higher UIDs downward in the RFC examples so clients can resume below `<LastUID>`):

- **`FETCH` / `UID FETCH` and `SEARCH` / `UID SEARCH`**:
  - The server processes up to `<N>` messages (note: for `SEARCH`, `<N>` bounds the number of searched messages, not the number of matched messages) and completes with `OK [MESSAGELIMIT <N> <LastUID>]`.
- **`STORE` / `UID STORE`**:
  - Updates flags for up to `<N>` messages and returns `OK [MESSAGELIMIT <N> <LastUID>]`; the client updates the message set or UID range to exclude already-processed UIDs and repeats until `MESSAGELIMIT` is absent.
- **`COPY` / `UID COPY` (Atomic)**:
  - Because `COPY` / `UID COPY` must remain atomic per RFC 3501 / RFC 9051, when the requested range exceeds `<N>`, the server copies no messages and rejects the command with `NO [MESSAGELIMIT <N> <LastUID>]`.
- **`MOVE` / `UID MOVE` (Non-Atomic)**:
  - Because `MOVE` / `UID MOVE` need not be atomic, the server moves up to `<N>` messages (emitting `COPYUID` and `EXPUNGE` responses) and returns `OK [MESSAGELIMIT <N> <LastUID>]`. For `UID MOVE`, the client can repeat with the same UID range; for sequence-based `MOVE`, the client must update the message set before repeating.
- **`UID EXPUNGE`**:
  - Caps the number of `\Deleted` messages expunged in a single command to `<N>`, returning `[MESSAGELIMIT <N> <LastUID>]`.

## 3. Relevance to `developing-today/code`

RFC 9738 offers a crisp protocol pattern for bounded batch execution: distinguishing atomic operations (fail fast with `NO` when over cap) from resumable non-atomic operations (return `OK` with a deterministic resumption watermark `<LastUID>`).

## 4. Verification Checklist for Integrator

- Verify the RFC Editor URL resolves and matches RFC 9738.
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).
