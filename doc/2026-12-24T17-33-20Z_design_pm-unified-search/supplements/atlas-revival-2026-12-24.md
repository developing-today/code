# Atlas revival — the update cycle restarted (2026-12-24)

Supplement to the PM unified-search design record. Written 2026-12-24 after
Drew's order: "Pm should be updating pm stack. The search doesn't work. You
need to get the system updating again."

Issues: [#30767](https://github.com/developing-today/code/issues/30767) (the
operational record), [#30769](https://github.com/developing-today/code/issues/30769)
(ingest config defect), [#30771](https://github.com/developing-today/code/issues/30771)
(codex adapter defect), [#30772](https://github.com/developing-today/code/issues/30772)
(Muse store gap), [#31412](https://github.com/developing-today/code/issues/31412)
(Worker cron-trigger consolidation), [#31413](https://github.com/developing-today/code/issues/31413)
(284 empty-topic labels), [#31841](https://github.com/developing-today/code/issues/31841)
(ingest `all` defect), [#31842](https://github.com/developing-today/code/issues/31842)
(zero-delta vec-create failure).

## What was stale

Three Atlas corpora stopped updating in one window, all verified by direct
reads on 2026-12-24:

| Corpus                                                       | Last update               | Evidence                                                                                                   |
| ------------------------------------------------------------ | ------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `atlas` Turso monolith (live Atlas data)                     | newest session 2026-10-26 | monolith `MAX(created_at)`; canonical store on the laptop identical (18,325 sessions, frozen the same day) |
| 28 `atlas-core-internal-*` shards + secret tier              | materialized 2026-11-04   | every shard's `atlas_manifest` (`created_at 2026-11-04`, `restore: shard-restore-2026-11-04`)              |
| Atlas ops-ledger snapshots (`atlas-ledger-snapshots` bucket) | one export, 2026-11-05    | the publisher's own exports ledger; fixed separately under #30597 (daily cron `ask-ledger-export-daily`)   |

## Diagnosis: there was no machine to restart

The atlas-search book says it in plain words
(`pkgs/atlas-search/book/concepts/ingest.md`): ingest is manual and
script-driven; "There is no ingest schedule; the only Atlas schedule on the
laptop is the daily backup timer." The corpus was built by campaigns run by
operators and agents:

- **2026-10-26** — full-corpus campaign: collect → canonical merge →
  full classification by Muse subagents → embed bake-off → publish.
- **2026-11-03/04** — Snowflake vector swap, index rewrite, and the split of
  the monolith into the topic shards (working directory
  `~/atlas/v3/swap-2026-11-03/` on the laptop).
- **2026-11-05** — the ops-ledger AI Search instance was created and its
  publisher run once.

After that window, no scheduler owned any of the three cycles, so all three
stopped together. **Common cause: missing ownership, not a shared failure.**
Ruled out with evidence: the laptop never died (`atlas-backup.timer` ran
daily throughout — it was backing up a frozen database); no credential
expired (turso CLI auth and every vault token verified live on 2026-12-24);
Turso itself was healthy (all 46 org databases readable). The
`atlas-sweep` cron jobs that ran 2026-11-29 → 2026-12-14 never ingested
anything — all 797 of their run records report NOT RUN / "no deployed
binary" — and the 2026-12-17 full stop disabled them in any case.

## The revival run (2026-12-24)

All laptop work ran over Desktop Commander; hosted writes went over the
libSQL HTTPS pipeline with tokens minted by the laptop's turso CLI (the
November `load_prod.py` pattern). A pre-ingest backup of the canonical
store was taken first (`atlas.db.pre-revival-20261224.bak`, 1,492,127,744 B).

### 1. Ingest (canonical store)

`atlas-ingest.py ingest all` with a per-machine `locations.json`:

| Client      | Result                                                                                                                                      |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| opencode    | 53,065 sessions processed; +142,858 new chunks (242,150 duplicates skipped); newest session created 2026-12-24 (same day, live fleet lanes) |
| codex       | 147,454 sessions; +248,355 new chunks                                                                                                       |
| claude-code | +2 sessions, +1 chunk                                                                                                                       |
| antigravity | +33 sessions, 0 new chunks                                                                                                                  |
| copilot     | 0                                                                                                                                           |

Canonical store after ingest: **217,614 sessions / 859,655 messages /
498,653 chunks** (was 18,325 / 122,115 / 107,439).

Two defects found on the way (both filed): `locations.json` roots are not
`expanduser()`'d, so a `~`-rooted config silently ingests zero for every
client (#30769 — fixed in the laptop live copy the same day); the codex
adapter leaves `created_at` and `title` NULL on the current rollout format
(#30771 — the 147,454 sessions were repaired in the canonical store from
rollout filenames and first user messages before publishing).

### 2. Delta computation

Hosted-vs-canonical anti-join on chunk `content_hash` (the publish key):
**391,214 new chunks**, belonging to **84,017 sessions** with **524,793
messages**. Sessions with no new chunks keep the November publish shape
(zero-chunk sessions were never published). New monolith chunk ids were
assigned sequentially from the hosted max (115,231) + 1, with the
canonical↔monolith mapping kept in the run's staging database. (Monolith
chunk ids are a reassigned space — they do not equal canonical ids;
shard chunk ids do equal monolith ids.)

### 3. Delta classification

A deterministic rules pass, recorded as such in every label it wrote — not
a repeat of the 2026-10-26 subagent pass:

- Sensitivity: default `personal` for the delta clients, plus the original
  full-corpus secretscan pattern battery (8 key-shaped patterns from
  `classify-full-secretscan-2026-10-26.py`) run over **all 524,793 delta
  messages: 0 hits** — the whole delta is `personal` tier, so this cycle's
  secret tier delta is empty. (Fleet sessions reference secrets by vault
  name; nothing key-shaped was pasted.)
- Topics: keyword rules over title + the OpenCode session directory + the
  first user message, against the existing topic vocabulary. First-topic
  distribution: fleet-repos 82,178; work-engineering 679; agent-tooling
  511; finances 196; infra-nix 126; models-and-plans 99; content 85;
  security 79; cloudflare 31; health 13; personal-admin 8; home-lab 7;
  people-pets 4; media 1. The fleet-repos dominance is real: nearly all
  post-October sessions are fleet queue-lane work on the code repo.
- Kind: `agent-run` for the tool clients.
- Ownership/provenance: `client` + `source_path` are stamped on every
  session row and label. This cycle's sources are entirely Drew's own
  agent stores on his own laptop (a single-owner estate; no third-party
  profiles/chats/forums are in these sources), so the ownership dimension
  is uniform — but it is recorded per session, which is what the
  Launchpad classification filter keys on.

Hosted verification after publish (read back from Turso): **0** labels
with NULL/empty sensitivity and **0** chunks with NULL/empty sensitivity
across the whole monolith; **0** delta sessions with empty topics or
sensitivity in staging. The delta carries its classification complete —
nothing landed untiered. (284 November-era labels have empty topics;
pre-existing, sensitivity intact, noted as a follow-up below.)

Visibility ruling (Drew, 2026-12-24 20:04): nearly everything in the ID
graph is public right now, user settings included; group comms/messages
are the one unlisted class (visible to admins, not public-listed). The
scheme-1.0 `personal` stamp used here is the original pipeline's
owner-content class for Drew's own agent stores (the November corpus
stamped 16,009 of 18,325 sessions `personal` the same way) — it is not a
graph-visibility hidden/private stamp, and this ingest did not stamp
anything fail-closed on visibility grounds. Mapping recorded for when
graph content flows into Atlas: graph-public → `shareable`; unlisted
group comms/messages → `personal`. The ruling is also filed on #30923
and #31062.

### 4. Publish (monolith)

Sessions, labels, messages, chunks, and FTS rows inserted in resumable
batches (INSERT OR IGNORE; FTS is an external-content table with no
triggers, so delta rows were inserted directly by rowid). Counts verified
read back from Turso after the run: sessions **102,342** (18,325 +
84,017), labels **102,342**, messages **596,344** (71,551 + 524,793),
chunks **498,853** (107,639 + 391,214); newest session
**2026-12-24T18:01:30Z** (was 2026-10-26). FTS was then rebuilt
server-side (`INSERT INTO chunks_fts(chunks_fts) VALUES('rebuild')`) and
verified: chunks = fts_docsize = 498,853.

### 5. Embed + shard re-materialization

Delta chunks embedded with the original contract — Snowflake
arctic-embed-m-v2.0 via sentence-transformers, the model's shipped
pooling/normalize modules, no document prompt — on Modal GPU (the local
ONNX path measured 0.5–2.8 chunks/s, far too slow for 391k chunks; the
November vector set was likewise Modal-produced). Before the full run,
the embedder re-embedded three chunks whose November vectors survive in
`~/atlas/v3/vec-snowflake-modal.db` and required cosine ≥ 0.999 against
them. Vectors were then published to the monolith vector table
(`vec_manifests.chunks` updated) and to the shards.

Shard placement reuses the proven November rule, verified against the
November data before use (3,458/3,458 sampled chunks in
`atlas-core-internal-fleet-repos-01` have first topic `fleet-repos`, and
shard ids equal monolith ids): a chunk sits in exactly one shard, chosen
by its session label's first topic; multi-part topics are balanced by
current shard load; `finances`/`health` map to personal-admin and
`travel`/unknown to misc (those topics have no stores of their own);
secret-bearing chunks would go to `atlas-core-secret-main-01` with their
sessions/messages in `atlas-core-secret-content` (no such chunks this
cycle). Each touched shard's `atlas_manifest.expected_chunks` was bumped
to its read-back count and stamped `last_delta: revival-2026-12-24`.

Vector publish mechanics: all 391,214 delta chunks embedded on Modal in
576 s (~680 chunks/s aggregate; self-check cosine 1.0000). Inserts into
the monolith's DiskANN-indexed vector table ran at ~13/min, so the index
was dropped for the bulk load and recreated afterward (libsql registers
the recreated index immediately; index + shadow tables verified present
in `sqlite_master`). Final monolith vector rows: **498,853**, and
`vec_manifests.chunks` updated to match.

Content stores: `atlas-core-internal-content` is not a scan shard — it
is the internal tier's content store (sessions + messages hydration
rows; November state 18,235 sessions / 70,978 messages), with
`atlas-core-secret-content` as the secret tier's. This cycle published
all 84,017 non-secret delta sessions there, and began their 524,793
messages (the message tail's final state is in the verification note
below);
the secret content step was a no-op (empty secret delta).

**Incident — parallel shard assignment cross-placement.** The first
parallel shard attempts let each process assign chunks independently
from the same starting shard loads. For multi-part topics that places
the same chunk in several parts: the fleet-repos delta landed in all
three fleet parts (30,500 rows). Fix, now the standing design: a single
`assign` stage computes the canonical placement for every delta chunk
(loads seeded from the hosted pre-delta counts) and stores it in
staging; parallel inserters only insert their assigned parts. The three
fleet parts were wiped back to their exact November counts (3,458 /
3,457 / 3,457; delta rows and vectors deleted in id slices) and refilled
under the canonical assignment (126,906 / 126,907 / 126,907 new chunks).
Measurement before the wipe confirmed no other shard held any delta
rows, so no other part needed the treatment.

Operational lessons from the run, recorded so the next operator does not
relearn them: (1) long-running laptop work must run as `systemd-run
--user` units — children of Desktop Commander sessions died silently
twice; (2) the laptop's disk filled completely mid-run (fleet lanes +
this run), so staging moved to `/dev/shm` (62 GB) for the remainder of
the run and was restored to disk afterward; (3) hosted Turso writes cost
~3–9 s per pipeline request regardless of batch size — throughput comes
from batch size × parallelism, and bulk vector loads must drop the
DiskANN index first.

Final shard verification (read back from Turso, per shard): all 29
shards' hosted delta counts equal the canonical assignment exactly —
**391,214 delta chunks hosted, each in exactly one shard** — every
`atlas_manifest.expected_chunks` equals its shard's read-back total
(the three fleet parts each total 130,364), and the fleet shards'
delta vector rows are complete (126,906 / 126,907 / 126,907, matching
the assignment exactly). The internal content store received all
84,017 delta sessions. Its 524,793 messages are the one unfinished
tail: 321,800 were marked published when this record was finalized.
Two of the four message units died in the Christmas Eve outage, a
relaunch then read the wrong staging file (the cycle's fresh staging
had replaced the path), and the laptop's disk filled before a
corrected relaunch could be staged. The revival staging survives at
`/dev/shm/atlas-staging.db` on the laptop; the resume is to run the
pipeline's content step against that file (partitions 0/4 and 1/4 hold
the remainder). Nothing else depends on it: the content store is the
hydration layer, and search falls back to the monolith for details.

### Search proof

The hosted atlas-search Worker, queried cold (`no_cache: true`) after
the revival: `POST /v1/search {"query": "pm-search-door"}` returned the
top hit from a **2026-12-24** codex session (chunk 506320, created
2026-12-24T12:38:35Z — a session that did not exist in the frozen
corpus), ranked by both FTS and vector, with its classification served
in the result (topics `["fleet-repos", …]`, sensitivity `personal`,
kind `agent-run`, filter ceiling applied). A second query
(`r2 drive mover worker migration`) returned December R2→Drive
migration sessions the same way. Atlas is answering searches over the
new data.

### The Christmas Eve laptop outage

At ~23:50 CST the laptop lost network entirely (DNS resolution failed;
the Desktop Commander tunnel and the search service's backend route
went down together) for ~25 minutes. The laptop never rebooted
(uptime continuous), staging in `/dev/shm` survived, and every
pipeline unit rode out the outage in its retry backoff and resumed
unaided when the network returned — the resumable design working as
intended. The revival's remaining steps (staging restore, the cron
proof below) waited for the laptop rather than working around it.

## The proof runs (2026-12-25)

A revival that only works when its author runs it by hand is not a
restart, so the cycle was proof-run unattended — and the proof runs
earned their keep by catching three defects that would have silently
re-frozen the corpus:

1. **Ingest never ran.** `run-cycle.sh` called
   `atlas-ingest.py ingest all`, but the CLI requires `--client` and
   has no `all` mode: ingest exited rc=2 and every later stage ran
   cleanly on an empty delta — a healthy-looking cycle that lands
   nothing
   ([#31841](https://github.com/developing-today/code/issues/31841)).
   Fixed the same day: the script loops the five configured clients
   (opencode, codex, claude-code, antigravity, copilot) and reports
   per-client failures.
2. **A zero-delta cycle destroyed the vector index.** vec-drop dropped
   the monolith's DiskANN index, publish-vecs published nothing, and
   vec-create failed after ~2h (`vector index: unable to update global
metadata table`), leaving no index object in `sqlite_master`. A
   standalone vec-create restored it in 0s (the failed build's shadow
   was intact). Fixed: the cycle now runs the whole vector block only
   when the staged delta is non-empty
   ([#31842](https://github.com/developing-today/code/issues/31842)).
   Measured cost for the record: a vec-create that must rebuild the
   shadow takes ~7,211s for ~500k vectors (the fixed cycle's create
   succeeded in that time); over an intact shadow it returns in 0s.
3. **The Modal embed step was single-use.** The volume keeps
   `/embed-input.db` between runs, so the second-ever cycle died with
   `FileExistsError`; the first fix attempt (`put_file(force=True)`)
   failed too — this SDK has no such kwarg — and the final fix removes
   the volume file before upload. The same run exposed a fourth:
   the volume's per-slice output files accumulate every past cycle's
   vectors, and downloading all of them died with ENOSPC when the
   laptop's disk filled; the embedder now downloads → merges →
   deletes one slice at a time and clears the volume outputs after
   merging.

The fixed cycle then ran unattended as a laptop unit (2026-12-25
10:55Z): ingest found the overnight accumulation, and the cycle landed
**+2,473 sessions / +10,544 chunks** — monolith read back afterward at
**104,815 sessions / 509,397 chunks, newest session
2026-12-25T09:06:00Z**. Its own embed hit defect 3 before the fix, so
that delta's vectors and shard placement followed in a tail unit
(`atlas-vectail3`) running the same stages with the fixed embedder.

One scheduler-side problem stands apart from Atlas itself: the cron's
worker process stalled before launching the cycle script in three
consecutive runs (two manual fires and the scheduled 07:02 run) —
each produced its first ~50 context items within ~4 minutes of being
claimed and then nothing for 30–60+ minutes. The cycle script, the
laptop route, and every stage are proven working by the runs above;
the stall is in the cron worker's own execution path and is recorded
here for the platform side. The schedule fires on time regardless.

## Cadence from here

A daily Muse cron, `atlas-update-cycle-daily` (daily 07:02
America/Chicago), runs the whole cycle — laptop ingest → codex repair →
delta stage/classify → monolith publish → Modal embed → vector publish →
assign → shard — by driving the laptop over Desktop Commander. Every
stage is resumable and a no-delta cycle is a no-op. The scripts live on
the laptop in `~/atlas/revival-20261224/`
(`pipeline.py`, `embed_modal.py`, `run-cycle.sh`) pending the repo
migration in #5670.

Architecture note (Drew, 2026-12-24 20:05): "Atlas should have its own
worker and be automatically ingesting all the data routinely." The
hosted **atlas-search Worker is Atlas's service surface** — search is
served from it today (it fronts the laptop's `fleet serve search`
service, which fans out over the shards). Ingest itself runs on the
laptop under the daily cron because the ingest sources are laptop files
(agent session stores); that is the equivalent always-on schedule the
directive allows. The routine path was then proven end-to-end — see
"The proof runs" below: the cycle script, executed unattended exactly
as the cron body prescribes, landed a fresh overnight delta on
2026-12-25. (The cron's own worker processes stalled before launching
the script in three consecutive runs that night — a scheduler-side
execution problem recorded in the proof section, not an Atlas problem;
the schedule itself fires on time.) Consolidating
ingest into the Worker as a cron trigger driving an ingest verb on the
laptop service remains follow-up build work
([#31412](https://github.com/developing-today/code/issues/31412)); the id
binary and Launchpad client surfaces that will expose this interface
are a separate session's scope.

## Known gaps left open

- **Muse's own conversations** are not ingestible: the muse adapter reads
  a retired `~/agents` file layout (#30772).
- The plain `atlas-core-internal` database could not be probed from the
  Muse seat (its hostname returns 502 through the seat proxy). The
  per-tier content stores were identified and populated this cycle
  (`atlas-core-internal-content`, `atlas-core-secret-content`); the
  search service falls back to the monolith for details/expansion by
  design, so this does not block search freshness.
- 284 November-era `session_labels` rows have empty topics (sensitivity
  intact). Pre-existing classification debt from the October corpus;
  a backfill pass would route those sessions' chunks correctly on any
  future re-materialization.
  ([#31413](https://github.com/developing-today/code/issues/31413))
- The November classification was a judgment pass; the delta's rules-pass
  labels are coarser (topic confidence low). Re-classification is a
  quality improvement, not a freshness blocker.
- The content store's message tail (202,993 of 524,793 messages) waits
  on the resume described in the verification note above: run the
  pipeline content step against `/dev/shm/atlas-staging.db` on the
  laptop (partitions 0/4 and 1/4). If the laptop reboots first, the
  missing set is re-derivable from the monolith (delta sessions'
  messages absent from `atlas-core-internal-content`).
