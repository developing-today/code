# ChatGPT export identity importer — #2072 R3

This importer turns the weekly ChatGPT data export into a small, local
identity record for PM attribution. It preserves the export's native
`conversation_id` and joins it to the queue's R1 assigned session ID
(`asg_` + 32 lowercase hex digits) only through an explicit map. It does
not infer a match from worker name, title, timestamps, or similar text.

## Weekly input

ChatGPT does not provide this export through an API. Once a week, download
the account export and place its ZIP in:

```text
~/atlas/chatgpt-usage-export/inbox/
```

The Monday 08:00 local user timer imports the newest top-level ZIP. An
unpacked directory of `conversations*.json` shards can also be supplied
with `--export-root`. Keep the original export; the importer only reads
it. Exports older than ten days are rejected so a previous week's data
cannot look current.

Create `~/atlas/chatgpt-usage-export/mapping.jsonl` with one row per
exported conversation:

```json
{ "conversation_id": "native-export-id", "assigned_session_id": "asg_0123456789abcdef0123456789abcdef", "worker_id": "agent-next-27-local" }
```

`conversation_id` is the export's `conversation_id` field, falling back
to its `id` field as the existing Atlas adapter does. `assigned_session_id`
is the durable R1 identity minted for that worker at queue pickup. Every
conversation in the export must have exactly one map row, and every map row
must name a conversation in that export. Add or update the explicit row
when the weekly export arrives; the importer stores no message text.

## Output and failure behavior

The importer writes `latest.json` and appends `history.jsonl` under
`~/atlas/chatgpt-usage-export/`. A success record contains native
conversation IDs, assigned IDs, worker IDs, timestamps, model IDs when
present, and message counts. Token usage is `null`: the export does not
provide the per-session token totals needed for a truthful usage reading.
The exported file's modification time is retained as `exportedAt`; an
unchanged weekly archive remains readable only while it is within the
10-day freshness bound, and its stable IDs make re-reading idempotent.

Missing, stale, invalid, or unmapped input replaces `latest.json` with a
failure status and an empty `sessions` array, and the command exits
non-zero. No conversation content is written to the output.

## Run and test

```sh
python3 pm-stack/chatgpt-usage-export/chatgpt_usage_export.py \
  --export-root ~/atlas/chatgpt-usage-export/inbox \
  --mapping ~/atlas/chatgpt-usage-export/mapping.jsonl \
  --out-dir ~/atlas/chatgpt-usage-export
python3 -m unittest discover -s pm-stack/chatgpt-usage-export -p 'test_*.py'
```

`install-laptop.sh` installs the user units and enables the weekly timer.
It does not request or download an export; the account export remains a
manual input.

## Schedule Registry

`chatgpt-usage-export.timer` (`OnCalendar=Mon *-*-* 08:00:00`,
`RandomizedDelaySec=10m`, `Persistent=true`, triggering
`chatgpt-usage-export.service`; installed via `install-laptop.sh`) is tracked
in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)
under **Surface 2b**. Update the registry whenever the unit cadence,
randomization window, or deployment state changes.

Under **Surface 4** (GitHub Actions schedules in
[`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)),
`pm-stack/chatgpt-usage-export/test_chatgpt_usage_export.py` currently runs
locally via `python3 -m unittest discover -s pm-stack/chatgpt-usage-export -p 'test_*.py'`
and is not yet wired into
[`.github/workflows/pm-stack-tests.yml`](../../.github/workflows/pm-stack-tests.yml)
(`17 7 * * *` UTC + `workflow_dispatch`). Update this section when the suite
is added to nightly CI.
