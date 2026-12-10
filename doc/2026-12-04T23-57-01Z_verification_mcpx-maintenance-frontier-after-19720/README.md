# mcpx maintenance (#12459) — frontier re-verification after slice #19720

- Slice: #19934 (bounded slice of programme tracker #12459, per CORE §5 tracker handling)
- Lane: 1722-N (delta PRESS, 2026-12-04) · Seat: archer
- Verified at: 2026-12-04T23:57:01Z (all reads firsthand via `fleet gh api`, REST, this lane)
- Predecessor record: slice #19720 / PR #19738 (merged 2026-12-04T17:28:38Z, merge commit `ea36e47b8834db553e38db505e2b802e0b6eb5af`)

## Question

Slice #19720 left a strict wake on this tracker: #10471 closes OR a new native sub-issue appears. #10471 updated at 2026-12-04T21:46:40Z, after that record. Did the wake fire, and what is the frontier now?

## Findings (firsthand, this lane)

- Tracker #12459: OPEN, labels `priority/low, app/mcpx, epic, kind/tracker, epic/mcpx-maintenance`; 14 comments; last update 2026-12-04T17:28:38Z (the #19720 landing).
- Native sub-issues: exactly 3 — #18285 CLOSED (maintenance roster linked, 2026-12-01), #19720 CLOSED (predecessor slice), #10471 OPEN. No new native sub-issue has appeared.
- **The strict wake has NOT fired**: #10471 is still OPEN and no new sub-issue exists. But #10471's state changed materially after #19720, per its own newest comments (read firsthand, all 78):
  - PR #15609 — the over-budget implementation — has MERGED at `1685021135b274e674ceb775371eeb2390522a6d`; the implementation is on current main (follow-up note 2026-12-04T21:46:40Z).
  - What remains is only the timing verdict: the full `mcpx.yml` run 47324615500 was cancelled after 1,815s when the Ubuntu nightly stress leg failed first, yielding no valid `basic: test` timing; the isolated current-main dispatch (`cd pkgs/mcpx && go test ./... -count=1 -timeout 25m`) is still queued with no run ID, Fleet handle `fp_4e1e97d6e061fe09450c1690c02b9dcc`.
  - #10471 is owned by queue task 23683, parked at 2026-12-04T20:13:24Z on that queued dispatch. Labels: `kind/test, status/parked, priority/high, queue/parked, app/mcpx, effort/m, stray-work, stray/needs-parent`. This slice records that ownership and does not touch it.

## Verdict

The #12459 frontier is a single open item, #10471, and it is down to one outstanding measurement: a valid current-main `basic: test` timing against the unchanged 420s warning / 840s gross gate, waiting on one queued dispatch (`fp_4e1e97d6e061fe09450c1690c02b9dcc`). The implementation half of #10471 is done and merged. Nothing else on this tracker is open.

## Wake

WAKE-1722N-12459: discharged when Fleet handle `fp_4e1e97d6e061fe09450c1690c02b9dcc` produces a run ID / timing result, or #10471 closes — re-verify the frontier then. The predecessor strict wake (#10471 closes OR a new native sub-issue appears) remains in force alongside it.

## Scope note

Re-verification record only. #10471 / queue task 23683 not claimed; no CI run dispatched by this slice.
