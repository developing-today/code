# Research Supplement: RFC 9585 -- IMAP INPROGRESS Response Code

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b424` / Track C / `C562-C564`
- Primary Source: https://www.rfc-editor.org/info/rfc9585/

## Overview

RFC 9585 (M. Bettini; May 2024; Standards Track; EXTRA WG) extends IMAP
(RFC 9051) with the `INPROGRESS` capability and untagged response code so
servers can emit standardized progress notifications during long-running
commands (such as large `SEARCH`, `COPY`, or `EXPUNGE` operations) and prevent
clients from prematurely timing out idle connections.

## Wire Structure and Semantics

Servers supporting the extension MUST advertise `INPROGRESS` in `CAPABILITY`.
An untagged `INPROGRESS` response code MAY be emitted for any IMAP command and
MAY carry three ordered fields:

1. `CMD-TAG`: the originating command tag, or `NIL` if unavailable or if the
   tag contains the `]` character (clients avoid `]` in tags to preserve
   correlation when multiple commands are in flight).
2. `PROGRESS`: non-negative integer count of items processed so far (SHOULD be
   monotonically increasing). If unavailable, both `PROGRESS` and `GOAL` MUST
   be set to `NIL`.
3. `GOAL`: positive integer target count expected upon completion; MUST be
   greater than `PROGRESS` and SHOULD NOT change between successive
   notifications for the same command tag. If unknown, `GOAL` MUST be `NIL`.

## Defensive Client Validation

- Clients MUST NOT treat `PROGRESS` or `GOAL` as authoritative protocol data
  (for example, never substitute `GOAL` for the actual result count of a
  `SEARCH` command).
- Clients MUST disregard malformed notifications that could trigger arithmetic
  errors, including `GOAL = 0`, negative values, values `>= 2^32`, or
  `PROGRESS > GOAL`.

## Spec-Gen Takeaways

- Test parser rejection / discard paths for invalid `INPROGRESS` tuples
  (`GOAL = 0`, `PROGRESS > GOAL`, `PROGRESS = NIL` with non-`NIL` `GOAL`, and
  tags containing `]`).
- Treat `INPROGRESS` strictly as a liveness and UI-progress hint decoupled
  from command completion semantics.
