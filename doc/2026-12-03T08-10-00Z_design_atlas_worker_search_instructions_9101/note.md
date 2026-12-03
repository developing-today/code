# Atlas worker search instructions — design (#9101)

## 2026-12-03T08:10:00Z design: one canonical search section, copied verbatim to every worker surface

- **Issue:** developing-today/code#9101, workstream I of the Atlas program (#8983), for the design mill (#9091).
- **Status:** design for implementation.
  - It is the last missing versioned design in the #9091 set (ledger §3, box 2).
  - It writes the section the workers will be taught (§3) and names every surface it goes to (§4).
  - It changes no runbook and no job body itself. §8 files that rollout as slices of #9101.
- **Builds on:**
  - [proto design](../2026-11-12T23-59-00Z_design_atlas_v1_proto/note.md) §I, which sets the scope and the five things the section teaches;
  - [search v1](../2026-12-02T23-02-56Z_design_atlas_search_v1_9092/note.md) §5.3 and its slices A1 to A3 (#18627 to #18629, all merged), which fix the flag surface the section can teach;
  - the [classification model v1](../2026-11-21T21-32-00Z_design_atlas_classification_model_v1.md) and its disclosure contexts (#12404);
  - [query-as-data](../2026-12-02T22-57-34Z_design_atlas_query_as_data_9099/note.md) §2 and §5, which make every search a record;
  - the grounded `/ask` answer service (#18557).
- **Leaves alone:**
  - the flag semantics themselves, which stay §A's;
  - the benchmarks A6 and A7 (#18632, #18633), which change latency, not what a worker types;
  - the shared runbooks' other sections (queue, `fleet gh`, connect).

## 0. Current state (verified on `main`, 2026-12-03)

- **In-repo instructions:** `.agents/skills/fleet-operations/SKILL.md` has a four-line "Search the Atlas corpus" section. It teaches `fleet search 'QUERY' --k 5 --text`, `get-chunk --neighbors 2`, and that results are clamped to the seat's ceiling. It says nothing about when to search, about live state, about disclosure, or about provenance.
- **AGENTS.md** points to that skill under "Fleet commands". It is at 7,981 of its 8,000-byte budget, so it cannot take a new section.
- **Shared runbooks:** `repo-queue-worker-instruction.md` and its `-opencode`, `-openchamber` and `-nix` siblings live outside this repository (as [fleet-completion-usage](../agents/fleet-completion-usage.md) records). They carry queue, `fleet gh` and connect sections and no search section. They change through the repo-copy-first cron-definition workflow.
- **Muse lane job bodies:** the 21 claiming jobs carry the one-queue paragraph ([one-queue model](../living/one-queue-model.md), 2026-11-10) and no search text.
- **OpenChamber saved prompts:** these are copies that predate runbook edits. The one-queue rollout needed its own pass for them, and this one will too.
- **Flag surface, by entry point:**

| Entry point                                    | Ceiling                                                      | `--no-cache` | `--realtime` | Disclosure context                                         |
| ---------------------------------------------- | ------------------------------------------------------------ | ------------ | ------------ | ---------------------------------------------------------- |
| `atlas-search search`                          | `--max-sensitivity`, clamped by the service identity         | yes          | yes (A2)     | `--context`, default `fleet-internal`                      |
| `fleet search` (search verb)                   | `--max-sensitivity`, default `personal`, clamped server-side | yes          | **no**       | **none**; the request carries no context                   |
| `fleet search get-chunk`                       | through `--context`                                          | n/a          | n/a          | `--context` forwarded verbatim to `atlas-search get-chunk` |
| Worker `POST /v1/search` and MCP `search` (A3) | the agent ceiling, at most `personal`                        | `no_cache`   | `realtime`   | fixed at `hosted-per-user`                                 |

So the one CLI that workers are told to use is missing two things the section must teach: `--realtime` and `--context`. Slice I1 (§8) closes that before the section ships.

## 1. Goals and non-goals

Goals:

1. A worker checks Atlas for prior decisions and prior work before re-deriving them, and checks live sources for current state.
2. No internal-only search result reaches a public surface. This repository is public, so its issues, PRs and comments are public surfaces.
3. Every surface teaches the same text, and drift between copies is found by a grep, not by a reader.
4. Provenance needs nothing from the worker beyond one habit (§5).

Non-goals:

- New flags or new search behaviour. The section teaches what §A shipped.
- Forcing a search on every task. The section names the triggers; it does not add a gate.
- Teaching the service internals (routing, tokens, shard layout). Those stay in `pkgs/fleet/docs/verbs.md` §search and the Atlas book.

## 2. One canonical text, many verbatim copies

The section has one source of truth: `doc/agents/atlas-search.md`, beside the other worker rules in `doc/agents/` (queue claiming, command channel, testing doctrine). It is versioned by a marker on its first line:

```
<!-- atlas-search-section r1 -->
```

Rules for the copies:

- Every surface carries the text between the marker and `<!-- /atlas-search-section -->` **verbatim**, marker included. A surface may add one line before the marker naming where it came from.
- A change edits the canonical file first, bumps `rN`, then re-copies. A copy whose marker is older than the canonical one is stale, and nothing else is needed to say so.
- Drift check: `grep -o 'atlas-search-section r[0-9]*'` over every surface lists each copy's revision. For in-repo surfaces this runs in the docs check (slice I2). For the laptop runbooks and job bodies it is the read-back step of each rollout slice.

Why a copy and not a link: the runbooks and job bodies are read by sessions that may not have this repository checked out, and OpenChamber prompts are frozen text. A link would be a promise those sessions cannot keep.

## 3. The section (r1)

This is the text every surface receives. It keeps to what a worker types and decides. It is about 40 lines, so it costs a job body little.

```markdown
<!-- atlas-search-section r1 -->

## Search Atlas before re-deriving

Atlas is the fleet's corpus of past sessions, notes, designs, reports and
issue comments. Search it when the answer is history; read the live source
when the answer is state.

- **Search first** when you are about to: decide something that may already be
  decided; write a design or a diagnosis; debug a failure that looks familiar;
  or rebuild context on an issue whose comments do not explain how it got
  here.
- **Read live instead** for: open/closed state, labels, claims, CI results, the
  queue, and file contents on `main`. Live reads always win over a search
  hit. A hit is evidence of what was said, not of what is true now.

**How**

- `fleet search 'QUERY' --k 5 --text`, then
  `fleet search get-chunk ID --neighbors 2 --text` for the full chunk and its
  source.
- Narrow with `--since YYYY-MM-DD`, `--project`, `--kind`, `--mode fts` (exact
  words, names, error strings) or `--mode vector` (paraphrase).
- `--max-sensitivity` is a request; the service clamps it to your seat's
  ceiling. Say which ceiling you searched under. A miss is not proof that
  nothing exists.
- `--realtime` when a result older than a few minutes would mislead you (you
  just landed the thing you are searching for). `--no-cache` when you suspect
  the cached answer itself. Neither is the default; most searches need
  neither.

**Disclosure: where the result is going decides what you may search**

- Anything you will paste onto GitHub (issues, PRs, comments, commit
  messages) is public. Search with `--context public-surface`; it returns only
  `shareable` results. Never paste, quote or paraphrase a result from a
  wider search onto a public surface.
- Working notes that stay inside the fleet use the default context
  (`fleet-internal`).

**Provenance**

- Each search is recorded with its parameters, context and tool versions; you
  do nothing for that. When a search result drives a decision, put the
  `query_id` from the output in your issue note next to the decision.

**Atlas or /ask**

- Atlas: "what did we decide / try / find before?"
- `/ask` on the PM aggregator: "what is the state of X right now?" from
  registered operational sources, each answer cited and dated.
- GitHub and the queue directly: anything you are about to act on.

<!-- /atlas-search-section -->
```

Notes on choices made in the text:

- **The triggers are concrete acts**, not a rule like "search before every task". A rule that fires on everything is ignored; a rule that names the moment a worker is about to re-derive something is followed.
- **`--realtime` and `--no-cache` are both taught, and both are off by default.** §A's staleness window is ten minutes and the corpus watermark already invalidates on promote, so the plain search is right almost always. The text names the one case each flag is for.
- **Disclosure is taught by destination**, which a worker knows, rather than by sensitivity level, which it does not. `public-surface` maps to the `shareable` ceiling in `DisclosureContext::ceiling()`.
- **The `query_id` habit is the only explicit provenance step.** Everything else in §G is automatic (§5).
- **`/ask` and the ask-ledger.** The ask-ledger (`atlas-ask-ledger`) is a store of Atlas's own past asks. It is not a tool a worker calls, and the [sources inventory](../atlas-sources-inventory.md) already rules it out as a corpus source. The tool workers need to tell apart from Atlas is the grounded `/ask` service (#18557), so the section names that.

## 4. Surfaces

| Surface                                                              | Where it lives                  | How it changes                                                                                                                  | Read-back                                                  |
| -------------------------------------------------------------------- | ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| Canonical text `doc/agents/atlas-search.md`                          | this repository                 | PR                                                                                                                              | docs check (I2)                                            |
| `.agents/skills/fleet-operations/SKILL.md` "Search the Atlas corpus" | this repository                 | PR; the current four lines are replaced by the verbatim copy                                                                    | docs check (I2)                                            |
| `AGENTS.md`                                                          | this repository                 | none: no byte budget. Its "Fleet commands" line already sends workers to the skill                                              | n/a                                                        |
| `repo-queue-worker-instruction.md` and its three siblings            | laptop, outside this repository | repo-copy-first cron-definition workflow: copy, edit, review, then publish; the copy sits next to queue, `fleet gh` and connect | marker grep on the published files                         |
| Muse lane job bodies (claiming jobs)                                 | Muse job definitions            | the same pass as the one-queue paragraph used: update each enabled claiming job, then read each one back                        | marker grep on each live job body; count matches job count |
| OpenChamber saved scheduled-task prompts                             | OpenChamber                     | their own pass, because they predate runbook edits                                                                              | marker grep on each saved prompt, or a filed gap issue     |

The schedule registry (`doc/fleet-schedule-registry.md`) changes only if a slice creates or retires a schedule. None of these slices does; they edit text inside existing schedules.

## 5. Provenance (§G) — what is automatic and what is not

Automatic, on every search through the service or the Worker:

- the query record (`atlas-query-trace/v1`) with `disclosure_context`, `parameters_hash` and the tool `provenance` block (§G §2, §5);
- the `query_id` in the response, which `fleet search --text` already prints;
- on the Worker route, a `search_history` version when the caller names a `session`.

Explicit, and the only thing the section asks:

- When a search result drives a decision, the worker writes the `query_id` into the issue note beside the decision. That ties a public decision to an internal record without copying internal text onto GitHub.

Not asked: workers do not pass a `session` to the Worker route by hand. Lanes that reach Atlas through the Worker get a session name from their harness when that harness gains one, under §G, not through this section.

## 6. Ordering and gates

1. **I1 first.** `fleet search` gains `--realtime` and `--context`. The section must not teach a flag the CLI rejects.
2. **I2** lands the canonical text and the in-repo copy, with the drift check.
3. **I3 to I5** copy r1 to the laptop runbooks, the Muse job bodies and the OpenChamber prompts. Each is a separate slice, because each has its own write path and read-back.
4. **I6** is the spot-check (§9), after I3 and I4.

Nothing here waits on A6 or A7. They change speed, not the surface.

The laptop-side slices (I3, I5) need the laptop to be up and use its existing publishing workflows. They create no schedules, touch no secrets and need no hardware beyond that.

## 7. Open questions (each with a default)

- **Should `fleet search` default `--context` to `public-surface` on sandbox seats?** Default: no. The search verb's default stays `fleet-internal`, matching `atlas-search`, and the section teaches the flag by destination. Revisit if the spot-check shows a leak.
- **Should the in-repo copy live in `AGENTS.md` instead of the skill?** Default: no, because of the 8,000-byte budget. If the budget is raised, a two-line pointer is enough.
- **Hosted MCP clients (Claude Code connectors) have no `--context` choice.** Default: leave it. The Worker fixes `hosted-per-user` at `personal` or below, and the section's GitHub rule still holds for whatever the client pastes.

## 8. Implementation slices

Each is filed as a native sub-issue of #9101: I1 #18936, I2 #18938, I3 #18939, I4 #18940, I5 #18941, I6 #18942. Native dependency edges record the order in §6 (I2 after I1; I3 to I5 after I2; I6 after I3 and I4).

| Slice | Title                                                                                              | Done when                                                                                                                                                      |
| ----- | -------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| I1    | `fleet search` passes `--realtime` and `--context` through to the service and standalone           | Both flags parse, reach the request (`realtime` in parameters, `context` on the request) and are pinned by tests run remotely; `--help` and verbs.md list them |
| I2    | Canonical search section r1 in `doc/agents/atlas-search.md` and the skill copy, with a drift check | The file and the skill copy match byte for byte between markers; the docs check fails on a mismatch                                                            |
| I3    | Shared runbooks (four siblings) carry search section r1                                            | All four published runbooks contain `atlas-search-section r1`, read back                                                                                       |
| I4    | Muse lane job bodies carry search section r1                                                       | Every enabled claiming job's live body contains the marker; the count matches the job count                                                                    |
| I5    | OpenChamber saved prompts carry search section r1, or the gap is filed                             | Each saved prompt contains the marker, or an issue names each prompt that could not be updated                                                                 |
| I6    | Spot-check: a fresh lane follows the section on a task with known prior art                        | A recorded run on #9101 shows a search before re-deriving, the right context for a public note, and a `query_id` cited                                         |

These map to #9101's acceptance: box 1 is I3 (with I4 for the job bodies the issue names), box 2 is I5, box 3 is I6.

## 9. Verification

- **Static:** the drift grep (§2) over every surface lists `r1` and nothing older.
- **Flags:** I1's tests show `fleet search --realtime` sets `parameters.realtime` and `--context public-surface` returns only `shareable` rows against a fixture with one row of each sensitivity.
- **Behaviour (I6):** pick a task whose answer is already in Atlas (for example a question this design answered). Start a fresh lane on it and record on #9101: whether it searched before re-deriving, which context it used for anything it posted, and whether it cited a `query_id`. One pass is the acceptance; a miss becomes a revision of the section text (r2), not a new rule elsewhere.
