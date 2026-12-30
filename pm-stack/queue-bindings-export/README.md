# queue-bindings-export — fleet-queue bindings + pool producer (#18127)

The queue-side half of production rollup ingestion (issue #18127,
follow-on of #4825). The spend pipeline's attribution step
(`pm-stack/aggregator/src/spend-attribution.ts`) consumes two
queue-owned inputs — session → task → issue bindings
(`SpendLaneBinding[]`) and the project pool (`ProjectPoolItem[]`) —
but the aggregator never reads the queue's own store. This exporter
is the owner-side producer, in the shape of
`pm-stack/opencode-usage-export/`: a read-only pull over a queue
source dump, emitting versioned JSON documents with a coverage
block, atomically, on a 15-minute timer. The aggregator-side reader
is `pm-stack/aggregator/src/spend-ingestion.ts`.

```
~/atlas/queue-bindings-export/latest.json       bindings document
~/atlas/queue-bindings-export/pool-latest.json  pool document
~/atlas/queue-bindings-export/history.jsonl     one line per tick, success or failure
```

## Source dumps

The exporter reads two JSON dumps produced on the queue host by the
queue's own tooling (the queue worker's task/pool export step; the
exact dump command is the queue owner's, this exporter is only the
adapter that certifies and republishes them):

```json
{ "complete": true, "rows": [{ "session_id": "ses_...", "task_id": "task-1", "repo": "developing-today/code", "issue_number": 18127 }] }
{ "complete": true, "items": [{ "ref": "developing-today/code#18127", "number": 18127, "contentKind": "issue", "...": "full ProjectPoolItem" }] }
```

Bindings rows may also use the camelCase shape
(`{ sessionId, taskId, issueRef }`). Pool items are carried through
as full `ProjectPoolItem` objects; the exporter validates only their
identity fields (`ref`, `number`, `contentKind`).

## Coverage — the honesty contract

Each document carries
`coverage: { windowStart, windowEnd, ok }` for the exporter's stated
window (default trailing 200 h, `--window-hours`).

- `ok` is true **only** when the source dump asserted `complete: true`
  — every row for the window, no truncation. The exporter certifies
  exactly what its source certified, never more.
- A partial or unasserted dump still exports, with `coverage.ok:
false`; the aggregator's ingestion maps that to
  `sourceStatus != "ok"` and appends no rollups — suppression, never
  fabrication (#4825's core rule).
- Conflicting duplicates are a hard failure: one session bound to two
  different issues, or one pool ref with two identities, means the
  source disagrees with itself, and no silent pick is made.

Failure documents carry `status` + `attemptedAt` + `detail` and **no**
bindings/items — a failed tick can never look like a reading:

| Status           | Exit | Meaning                                                           |
| ---------------- | ---- | ----------------------------------------------------------------- |
| `source-missing` | 3    | a source dump file does not exist                                 |
| `read-failed`    | 6    | any other read error                                              |
| `invalid-source` | 7    | dump is not JSON, rows/items malformed, or conflicting duplicates |
| `invalid-args`   | 2    | bad command line                                                  |

## Run

```bash
node queue-bindings-export.mjs --bindings-source <dump.json> --pool-source <dump.json> --out-dir ~/atlas/queue-bindings-export
node --test pm-stack/queue-bindings-export/queue-bindings-export.test.mjs   # offline: fixture dumps
./install-laptop.sh   # on the laptop: install + enable the 15-min timer
```

The exporter never writes to any queue store; it only reads the two
dump files and writes its own output directory.

## Schedule

The laptop user timer ([`queue-bindings-export.timer`](queue-bindings-export.timer),
installed by [`install-laptop.sh`](install-laptop.sh)) runs every 15 minutes
(`OnCalendar=*:0/15`, `RandomizedDelaySec=20`, `Persistent=true`) and activates
[`queue-bindings-export.service`](queue-bindings-export.service) (`Type=oneshot`,
`TimeoutStartSec=120`). Update
[`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)
(**Surface 2b**) in the same pass whenever this timer cadence or unit
configuration changes.
