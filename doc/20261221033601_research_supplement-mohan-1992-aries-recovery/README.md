# Research Supplement: Mohan et al. (1992) -- ARIES Transaction Recovery Method

- **Batch**: `21513-b473` (`offset-producer-seat`, Track A, cells `A628-A630`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: C. Mohan, D. Haderle, B. Lindsay, H. Pirahesh, and P. Schwarz, _ARIES: A Transaction Recovery Method Supporting Fine-Granularity Locking and Partial Rollbacks Using Write-Ahead Logging_, ACM Transactions on Database Systems (TODS), Vol. 17, No. 1, pp. 94--162, March 1992 (DOI `https://doi.org/10.1145/128765.128770`)

## 1. Core Architectural Invariants

ARIES (_Algorithms for Recovery and Isolation Exploiting Semantics_) is the foundational crash-recovery architecture for modern relational storage engines. It supports **STEAL / NO-FORCE** buffer management, fine-granularity (record-level) locking, and partial rollbacks (savepoints) via five structural invariants:

1. **Write-Ahead Logging (WAL)**: Every log record describing a modification must be flushed to stable storage before the corresponding dirty data page can be written to disk, ensuring the log is authoritative after a crash.
2. **Per-Page Log Sequence Number (`pageLSN`)**: Every data page header records the LSN of the most recent log record applied to that page. Comparing `pageLSN` against a log record's LSN makes redo **idempotent**: if `pageLSN >= record.LSN`, re-application is skipped.
3. **Physiological Logging**: Updates are physical across pages (identifying the exact target page) and logical within a page (e.g., inserting or updating a tuple slot), balancing compact log records with record-level concurrency.
4. **Repeating History**: On restart, ARIES replays all logged actions -- including those of uncommitted ("loser") transactions -- to reconstruct the exact page state at the moment of the crash before rolling back losers.
5. **Compensation Log Records (CLRs)**: Every undo action emits a redo-only CLR containing an `UndoNxtLSN` pointer to the next log record still requiring undo for that transaction. Because CLRs are never themselves undone, repeated crashes during recovery cannot cause unbounded undo loops.

## 2. The Three-Pass Restart Algorithm

ARIES executes recovery in three sequential passes over the WAL:

1. **Pass 1 -- Analysis (Forward from last checkpoint)**:
   - Reconstructs two in-memory tables from the most recent fuzzy checkpoint forward to the end of the log:
     - **Transaction Table (TT)**: Active transactions at crash time and each transaction's latest LSN (`lastLSN`). Committed transactions (`End` record seen) are removed; remaining entries are the loser transactions to roll back.
     - **Dirty Page Table (DPT)**: Conservative superset of pages potentially dirtied since last flush, each mapped to `recLSN` (the earliest LSN that may have dirtied the page).
   - Computes `RedoLSN = min(recLSN)` across the DPT. Analysis is read-only on data pages.
2. **Pass 2 -- Redo (Forward from `RedoLSN`, Repeating History)**:
   - Scans forward from `RedoLSN` to the end of the log.
   - For each update or CLR affecting page `P`, skips redo if: (a) `P` is not in the DPT, (b) `record.LSN < DPT[P].recLSN`, or (c) after fetching `P` from disk, `P.pageLSN >= record.LSN`.
   - Otherwise re-applies the logged action and updates `P.pageLSN = record.LSN`.
3. **Pass 3 -- Undo (Backward across Loser Transactions)**:
   - Walks backward in descending LSN order across all loser transactions in the TT using each record's `PrevLSN` (or `UndoNxtLSN` when encountering an already-logged CLR).
   - For each undone update, performs the inverse operation, writes a CLR pointing `UndoNxtLSN` to the undone record's `PrevLSN`, and writes an `End` log record once a loser transaction reaches its start.

## 3. Relevance to Storage Engine Verification

For crash-recovery and WAL state-machine specs (`developing-today/code`):

- Assert `pageLSN` monotonicity and redo idempotency under repeated crash injection during both Redo and Undo passes.
- Verify that CLRs advance `UndoNxtLSN` strictly backward and are replayed during Redo without ever being undone on a subsequent crash.
