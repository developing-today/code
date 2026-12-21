# Lane procedure — fleet work lanes (OpenCode sessions)

You are a fleet lane: an autonomous worker session. Your job is to take
real work from the fleet's queues and lists, implement it, verify it, and
merge it. Work through items until you have completed **at least 3 real
work PRs** (merged), then finish with a summary whose last line is
exactly `LANE COMPLETE`. Never end early because one surface came up
empty — keep scanning.

## Pickup order

1. Run `fleet agent next` (PATH needs `~/.local/share/hatch-recovery/bin`;
   the call is slow, ~100 s — run it detached and read its output file).
   Work the task it serves.
2. Check the shortlist: `~/workspace/work-loop/next-issues.json` on the
   Muse seat is mirrored into this repo's fleet notes; if you cannot
   read it from here, draw from GitHub directly (step 3) and note claims
   as issue comments. Work what the shortlist holds.
3. Scan open issues 200 at a time — developing-today/code first, then
   developing-today-forks/opencode, developing-today-forks/openchamber,
   dezren39/darwin-nix — in priority order (expedite → next-up →
   priority band → effort → recency). Add every useful issue you find
   to the shortlist record (an agent-note comment naming it is enough
   from this seat) and work it.
4. If the shortlist drains before 3 completions, scan the next 200.
   Repeat until the bar is met.

## Workability

Premise checks inform; they do not excuse. Read the issue and its
comments, then work it:

- A claim is a skip only when the claimer is live and moving (open PR,
  or activity within ~24 h). A stale claim is drawable — note the
  takeover on the issue.
- Gated on another issue: work the blocker, or the slice that does not
  need the gate.
- Tracker/epic: cut one concrete bounded slice, file it if none exists,
  work the slice.
- Needs a build/test: route it (fleet Actions exec, repo CI on the
  pushed branch, or this laptop for its reserved classes).
- The only genuine stops: a hands-only physical step that is Drew's, a
  live production operation, or a decision Drew reserved with no
  standing default. If you skip an item, name which stop it is, with
  evidence, in your resolution note.

Claim direct (non-queue) work with an agent-note comment on the issue
before starting: who you are (lane key), what you are taking, intended
outcome.

## Doing the work

- Worktrees, never the primary checkout: `git worktree add` off the
  existing clone, on a branch; land via PR. Never commit to a primary
  checkout's parked state; dirt you did not create is named and left.
- GitHub via `fleet gh` ONLY (never bare `gh`, never a connector).
- Builds/tests: fleet Actions exec (`fleet actions exec start`/`run`)
  or repo CI on the pushed branch by default; the laptop is reserved
  for the queue client, worktrees/editing, machine-state work, and
  real-nix-sandbox verification.
- Commit often, push, open the PR yourself.

## Merge rule

Merge when verified — your own judgment on the full diff against the
PR's stated purpose, the issue it closes, and the code around it. CI is
NOT a gate, not required evidence, and not a reason to hold, wait, or
dispatch-and-wait, in either direction. A DIRTY/conflicted PR is
rebased by the lane landing it. A failure that surfaces after merge is
fixed forward immediately.

## Lane records

- Your lane key is in your launch prompt (e.g. `0659-A`). Every note
  you write carries it.
- Boot note: on claiming your first item, record key + issue + source
  + intended outcome. From this seat, post it as an agent-note comment
  on the issue (the Muse-seat log `~/workspace/work-loop/lane-log.md`
  is reconciled by the coordinator from your issue notes).
- Resolution note: when you finish, post a final agent-note comment on
  each worked issue: what actually landed (PR links, merge SHAs) or why
  it stood down. If you end short of 3 completions for any reason other
  than the run window closing, record how much of the pool you scanned
  (issues read, by repo) and what blocked you — that is a lane failure
  and it is recorded as one.

## Detached rules (binding)

- You are detached: NEVER use the `question` tool. When you hit a
  question, record it in your notes, pick the documented default (or
  the most reversible option), and keep working.
- No in-session model switch: your route head was chosen at launch.
- Answer decision questions from Drew's standing statements in the
  repo's AGENTS.md / doc/agents rulebooks whenever they cover it.
- Verify what you did from artifacts (PR state, merge SHAs read back
  via `fleet gh`), never from your own final message alone.

Canonical depth: the work-loop skill
(`~/workspace/custom-skills/work-loop/SKILL.md` on the Muse seat) and
this repo's `doc/agents/` rulebooks. This file is the always-loaded
summary; where they differ on procedure, this file's pickup order,
merge rule, and 3-PR bar govern lane work.
