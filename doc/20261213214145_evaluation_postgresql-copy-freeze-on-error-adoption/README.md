# PostgreSQL COPY Adoption Evaluation: FREEZE for Fresh Loads, ON_ERROR for Untrusted Ingest

Evaluation record for two COPY options that solve different problems
and are routinely confused: `(FREEZE true)` is a bulk-load optimisation
that is only legal for rows written into a table created or truncated
in the same transaction; `ON_ERROR` (PostgreSQL 17+) is an ingestion
tolerance control that skips malformed rows instead of aborting the
whole load — at the price of needing an explicit accounting of what was
skipped. Adopt each per pipeline, on its own preconditions.

Filed for developing-today/code#25155 (batch 21513-b121, Track H
follow-up; refs #21513, #18437, #20785). Source supplement:
research-supplement-postgresql-copy-bulk-load-freeze-on-error-where-21513-b121-v1.

## 1. FREEZE — what it does and when it is legal

Ordinarily, rows inserted by COPY carry the inserting transaction's ID
and pay a later vacuum pass (hint-bit setting and eventual freezing)
before they are visible-cheap. `COPY (FREEZE true)` writes the rows
pre-frozen, skipping that work — a real win on large fresh loads — but
only where the server can prove no older transaction could have a
claim on the rows:

- [ ] Precondition, exactly: the target table was created, or
      truncated, in the **same transaction** as the COPY. Any other
      shape is an error, not a silent no-op — so a pipeline either
      structures its load as create/truncate + COPY in one
      transaction, or it does not use FREEZE at all.
- [ ] Consequence recorded: because the rows are frozen at load,
      the usual visibility safety margin disappears — a load
      transaction that aborts after commit points elsewhere, or a
      table swapped in before validation, publishes unvalidated rows
      with no MVCC grace period. The pipeline's validation therefore
      runs **before** the swap/commit that exposes the table, and
      that ordering is written in the loader, not assumed.
- [ ] Admissible shape: initial loads, full-refresh staging tables,
      rebuild-from-source jobs (truncate + reload in one transaction).
      Inadmissible: appends to live tables, incremental upsert loads,
      any load interleaved with concurrent readers of the target.
- [ ] Measured, not assumed: the evaluation records load wall time
      and post-load vacuum work with and without FREEZE on a
      representative volume. On small loads the difference is noise
      and the structural constraint is not worth paying.

## 2. ON_ERROR — tolerance with accounting

Default COPY is all-or-nothing: the first malformed row aborts the
load. PostgreSQL 17 adds `ON_ERROR ignore`, which skips rows that fail
input conversion, and `REJECT_LIMIT n`, which caps how many rows may be
skipped before the COPY fails anyway. (`WHERE` clauses on COPY, where
used, filter rows by expression — a different mechanism from error
tolerance, and never a substitute for it.)

- [ ] `ON_ERROR ignore` is admissible only for untrusted external
      input (third-party CSV/text feeds) where a bad row is the
      sender's defect and the load's contract is "load what parses,
      report the rest". For first-party / generated data it is
      **inadmissible**: a malformed row there is our bug, and
      ignoring it converts a loud failure into silent data loss.
- [ ] `REJECT_LIMIT` is always set when ON_ERROR is set. An unbounded
      ignore can skip an entire file whose format drifted (a new
      delimiter, a shifted column) and report success; the limit is
      chosen from the feed's observed baseline error rate, and
      breaching it fails the load loudly.
- [ ] Skipped rows are counted and the count is a load output:
      rows read, rows loaded, rows skipped, with the skip count
      alerted on — not buried in a server log nobody reads. Where
      the server version exposes per-load error detail, it is
      captured; where it does not, the pipeline states that the
      _content_ of skipped rows is unavailable and compensates
      (e.g. a pre-load schema/format check on the file header).
- [ ] Constraints are out of ON_ERROR's scope, and the pipeline does
      not pretend otherwise: it covers input-conversion errors, not
      uniqueness or foreign-key violations — those still abort.
      A pipeline that needs constraint tolerance needs staging +
      merge, not a COPY flag.
- [ ] Format is pinned explicitly (FORMAT, DELIMITER, NULL, HEADER,
      ENCODING, QUOTE/ESCAPE) in the loader for every untrusted feed;
      ON_ERROR on top of server-default format guessing hides exactly
      the drift REJECT_LIMIT exists to catch.

## 3. Per-pipeline decision checklist

For each COPY pipeline in the repo, record one row:

| Question                                         | FREEZE                                   | ON_ERROR                                  |
| ------------------------------------------------ | ---------------------------------------- | ----------------------------------------- |
| Table created/truncated in the load transaction? | required                                 | irrelevant                                |
| Input source                                     | any (own loads typical)                  | untrusted external only                   |
| Bad-row contract                                 | n/a (errors abort, correctly)            | skip + count + limit                      |
| Validation point                                 | before exposing the table                | header/format pre-check + skip accounting |
| Verdict                                          | adopt / not-applicable / reject + reason | adopt / inadmissible / reject + reason    |

- [ ] Every COPY pipeline inventoried, or "no COPY pipeline in
      scope" recorded with the search that established it.
- [ ] FREEZE used only in the same-transaction create/truncate
      shape, with pre-exposure validation documented.
- [ ] ON_ERROR never appears without REJECT_LIMIT and a surfaced
      skip count; never on first-party data.
- [ ] Each adoption carries a measurement or a baseline error rate,
      not an assertion.

## 4. Non-goals

This evaluation does not change any live load, tune vacuum, or set
server configuration. Findings against a specific pipeline are filed
as focused issues with the §3 row for that pipeline as evidence.
