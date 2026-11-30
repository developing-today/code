# Design: review-loop fleet-monitor checks for verdict/packet reconciliation (#2312, as-built §7.3)

- **Date:** 2026-11-24
- **Status:** design (as-built record + remaining wiring slice); no new implementation in this doc.
- **Issue:** [#2312](https://github.com/developing-today/code/issues/2312) — implements §7.3 of the #2025 review-loop design. Depends on #2310 / #2311, both CLOSED.
- **Tracking / queue:** design-gaps audit [#13873](https://github.com/developing-today/code/issues/13873); queue task 21676 (slice 1).
- **Implementation base:** `pm-stack/fleet-monitor/review_loop_checks.py` (475 lines, landed via PR #10676, merged) + tests.

## 1. Problem + context (what breaks today, with evidence)

Without reconciliation, queue verdicts (agent-note verdicts, `review/second-pass` labels) drift from packet payloads (`review.pass`, interim-form packets): a verdict can exist with no live packet (protocol gap §6.4a), label pass ≠ payload pass ≠ verdict footer (count divergence), commissioned passes sit unclaimed/unverdicted past deadline (stale pass), and `review/*` labels survive issue closure (loop exited without terminal verdict, §7.4). Evidence: #2025 §7.3 names exactly these four gaps; the fleet monitor already reconciles queue↔GitHub hourly but had no verdict/packet duty until #10676.

## 2. Goals and explicit non-goals

**Goals:** (a) run the three §7.3 checks plus the §7.4 closure-label check inside the hourly monitor pass, report-only at Stage B; (b) repair count divergence from the packet payload (authoritative) with a recorded note; (c) surface stale passes in `assigned-tracker.md` like any assigned item.
**Non-goals:** no non-report action at Stage B (no auto-label, no auto-close, no packet mutation beyond the count-divergence repair note); no change to the pass payload schema (#2310) or label taxonomy (#2311); no real-time (non-hourly) triggering.

## 3. Alternatives considered (with honest tradeoffs, including do-nothing)

- **Do nothing:** keep hourly queue↔GitHub reconciliation only. Cost: verdict/packet drift stays silent; stale passes rot. Rejected — §7.3 exists because drift already happened.
- **Separate cron/sidecar checker:** independent script on its own schedule. Pro: isolation. Con: second schedule to operate, second summary to read, same data sources. Rejected — the monitor already owns the hourly pass and the run summary.
- **Chosen: extend the monitor's hourly pass (report-only).** Pro: one schedule, one summary, same queue+GitHub reads; Stage-B-safe by construction. Con: hourly latency (a divergence waits up to an hour) — accepted, matches the existing reconciliation cadence.

## 4. Chosen approach — interfaces, data model, security/capability

- **Module:** `pm-stack/fleet-monitor/review_loop_checks.py` — pure functions over (queue items, GitHub labels, packet payloads, verdict footers); no network inside the checks, all I/O at the monitor-pass boundary. Checks:
  1. **verdict-without-packet:** verdict agent-note or `review/second-pass` label with no live second-pass/interim packet → finding, handled like §6.4(a).
  2. **count-divergence:** label pass ≠ payload `review.pass` ≠ verdict footer → finding; repair source is the payload (authoritative); the repair is noted.
  3. **stale-pass:** commissioned pass unclaimed past normal claim latency, or artifact unverdicted past its effort-class deadline → `assigned-tracker.md` flag.
  4. **closure-label (§7.4):** `review/*` label surviving issue closure → finding.
- **Data model:** inputs are the monitor's existing reads (queue state, issue labels, packet payloads, verdict footers); outputs are findings appended to the run summary (only when fired) plus the §7.4/tracker flags. No new persisted schema.
- **Security/capability:** read-only at Stage B; the only write is the count-divergence repair note (attributed, payload-sourced). No credential changes; monitor's existing GitHub/queue scopes suffice.

## 5. Dependency-ordered build slices (each with acceptance)

- **S1 (done, #10676): checks as pure functions + tests.** Acceptance: unit tests plant each divergence and assert detection; no I/O in the check functions.
- **S2 (remaining): hourly-pass wiring + run-summary emission.** Acceptance: all checks run in the hourly monitor pass; run summary contains a section only when ≥1 check fires; a planted divergence (test issue with mismatched label/payload pass) is detected and repaired from the payload with a note; no check takes a non-report action at Stage B (audit the diff for write calls).
- **S3 (follow-up, not this design): Stage-C escalation policy** (when report-only graduates to auto-action). Acceptance: separate design + Drew-tracked decision.

## 6. Rollout + rollback

Rollout: land S2 wiring; observe one hourly cycle with planted divergence; then live. Rollback: revert the wiring commit (checks are pure and side-effect-free, so rollback = summary section disappears; S1 tests remain). No migration, no flag needed.

## 7. Verification plan (how we prove it works)

- Unit: planted-divergence tests per check (S1, landed).
- Live proof (S2): create a test issue with mismatched label/payload pass, run the hourly pass, confirm detection + payload-sourced repair note; confirm run summary shows findings only when fired; confirm zero non-report writes at Stage B (review monitor logs/diff).

## 8. Open questions (each with a named decider)

1. What are the numeric "normal claim latency" and per-effort-class unverdicted deadlines? — **Decider: Drew** (fleet-ops owner; S2 uses current tracker defaults until he sets them).
2. Does Stage C (auto-action beyond the count repair) ever graduate, and on what trigger? — **Decider: Drew**.
3. Should §7.4 closure-label findings auto-strip labels or stay report-only? — **Decider: Drew**.

## 9. Record

This dated doc (`doc/2026-11-24_design_id2312_review-loop-checks.md`) + source issue #2312 (link back from the issue) + queue task 21676 (complete on link + 9-point confirmation). Implementation of S2 wiring is explicitly out of this doc's scope per the task packet.
