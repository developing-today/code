# Placement framework — weekly audit sample (#16613, #4986 acceptance item 4)

- **Taken:** 2026-11-29T02:08:40Z, by lane 1952-C (bravo SUSTAIN work-loop run, 2026-11-28 19:52 CST).
- **Window:** one production week, 2026-11-22T02:08:40Z → 2026-11-29T02:08:40Z.
- **Policy audited against:** `doc/2026-11-03T15-10-56Z_design_task-placement-framework-v1/placement-policy.yaml`, version 1.1 (read firsthand from main at audit time).
- **Sample data:** `sample.json` in this folder — every row read firsthand from the fleet queue broker via `fleet queue show <task>` during this audit.

## Method

Emitted placement records are not retained centrally: the claim-path emitter
(`pkgs/fleet/crates/fleet-queue/src/client/placement_emit.rs`, on main) writes
each record only to the claiming client's stderr and, when
`FLEET_PLACEMENT_LOG` is set, to a local file on the claiming machine; emission
happens only when `FLEET_PLACEMENT_POLICY` is set on that client. The broker's
claim stamps are therefore the only centrally readable production record of
claim-path placements, and they fully determine what the emitter did for each
claim: the claim is the placement (#8187), the record's rule is `exception`,
its exception id is `E1-<claim date>-8187`, and its option is derived from the
claiming lane's family (`oc-*` → `opencode-session`, `code-*` → `Muse`, any
other lane → no record emitted, by design in `lane_option()`).

The sample is the 10 claim events named in the two most recent work-loop runs'
records whose claim stamps fall in the window — deterministic and reproducible
from the broker: tasks 25375, 25671, 25673, 25700, 26056, 26198, 26220, 26316,
26341, 26349 (claims 2026-11-27T00:42:32Z → 2026-11-29T00:38:43Z).

## Result

- **Records examined:** 10 claim-path placements.
- **Placement records emitted:** 2 of 10.
- **Exception placements (all of them, with exception ids):**
  - Task 26198 (#16088), claimed 2026-11-27T21:11:28Z by lane `oc-code-06` —
    option `opencode-session`, exception id **E1-2026-11-27-8187**.
  - Task 26056 (#15689), claimed 2026-11-28T01:11:39Z, progress lane
    `oc-code-03` — option `opencode-session`, exception id
    **E1-2026-11-28-8187**.
  - The other 8 sampled placements are exceptions in fact (the claim itself
    placed the work, outside the decision table) but carry **no exception id**,
    because no record was emitted for them: tasks 25375, 25671, 25673, 25700,
    26220, 26316, 26341, 26349 — all claimed under `any-*` lane ids, which
    `lane_option()` skips.
- **Agreements:** no sampled placement used an option outside the policy's
  option set; both emitted records carry the emitter's exception-id format and
  the `exception` rule the policy's E1 requires to be recorded.
- **Field-level audit limit:** supervision / `pool_read_at` / policy-version
  fields of the 2 emitted records cannot be re-checked from the broker — the
  records themselves exist only in the claiming clients' stderr / local logs
  (see Method). That is finding F1's second half, not an auditor shortcut.

## Findings (mismatches against the table, with the rule that should have fired)

- **F1 — E1 ("Record it") is unsatisfied for the majority claim path.**
  8 of 10 sampled placements emitted no placement record at all. Two verified
  mechanisms combine: emission is opt-in per client (`FLEET_PLACEMENT_POLICY`
  unset = fully silent), and every `any-*` lane — which is every Muse
  work-loop / `fleet agent next` claim, the dominant claim path in the sample —
  is skipped by `lane_option()` because its family names no option. The audit
  the framework's E5 review depends on cannot be run over records that are
  never written down centrally.
- **F2 — One recorded exception is R6-shaped work placed off-table.**
  Task 26056's sampled claim was a triage start (task progress: "oc-code-03
  triage start"). Triage verdicts are judgement work: Q4 → R6 → `Muse`. It
  was placed on `opencode-session` under the #8187 exception. Because the
  exception was recorded (E1-2026-11-28-8187), this is not a table violation —
  it is listed here as E5 requires reviewed exceptions to be surfaced. Task
  26198's shape (implementation) matches R4's option (`opencode-session`), so
  its exception placement chose the same option the default rule would have.
- **F3 — E3 expiry: the #8187 exception shape is long past its third
  occurrence.** E3 says a recurring exception is a missing rule: the third
  occurrence of the same shape must be filed as a framework-amendment issue
  instead of re-exceptioned. The claim-is-placement exception is emitted by
  construction on every `oc-*`/`code-*` claim (the broker holds 23,318 tasks).
  Recommendation, for the #4986 review round: promote claim-path placement to
  a rule in the policy (claim = placement; option from lane family, including
  the Muse work-loop family), and retain emitted records centrally (e.g.
  appended to the task row) so the weekly audit can field-check them.

## Acceptance mapping (#16613)

- [x] One production weekly sample taken from real placement records (claim
      path) and published as this dated record, linked from #4986.
- [x] Every sampled placement checked against the decision table; mismatches
      listed with the rule that should have fired (F1: E1; F2: R6; F3: E3).
- [x] Every exception placement listed with its exception id — the 2 recorded
      exceptions carry E1-2026-11-27-8187 / E1-2026-11-28-8187; the 8 unrecorded
      exception placements are listed individually above, which is itself F1.
