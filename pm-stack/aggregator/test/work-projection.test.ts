import { describe, expect, test } from "bun:test";
import {
  buildLifecycleEvidence,
  LIFECYCLE_STALE_AFTER_MS,
  projectWorkView,
  type WorkProjectionInput,
} from "../src/work-projection.ts";
import { projectLifecycleColumn } from "../src/work-lifecycle-policy.ts";

// #9468 MOB-01 — versioned canonical work read model and provenance.
// Oracle: the #9201 design §3.1 rules, exercised as a deterministic
// matrix over independent GitHub/Project/queue/session states.
// Golden shape: `pm_work_view/v1`; each fact carries source/revision/
// freshness or an explicit absent/stale/error state; unknown remains
// absent; stale/errors are never zero.

const GEN = "2026-11-25T12:00:00Z";
const base: WorkProjectionInput = {
  work: { authority_id: "fleet-authority", work_id: "9468" },
  generated_at: GEN,
  broker_observed_at: GEN,
};

describe("pm_work_view/v1 golden shape and provenance", () => {
  test("work_view_v1_shape_and_per_fact_provenance", () => {
    const view = projectWorkView({
      ...base,
      revisions: { fleet_work_version: "7", github_revision: "sha-1" },
      intrinsic_urgency: { value: "450", source: "fleet-policy", revision: "r1", observed_at: GEN },
      workflow_state: { value: "open", source: "fleet-lifecycle" },
      project_status: { value: "Todo", source: "github_project_4" },
    });
    expect(view.schema_version).toBe("pm_work_view/v1");
    expect(view.work).toEqual({ authority_id: "fleet-authority", work_id: "9468" });
    expect(view.revisions.fleet_work_version).toBe("7");
    expect(view.facts.intrinsic_urgency).toMatchObject({ value: "450", source: "fleet-policy", revision: "r1" });
    expect(view.facts.project).toMatchObject({ value: "Todo", source: "github_project_4" });
  });

  test("absent_dimension_stays_absent_not_zero", () => {
    const view = projectWorkView(base);
    expect(view.facts.importance).toEqual({ state: "absent", freshness: "absent" });
    expect(view.facts.intrinsic_urgency.state).toBe("absent");
    // Effective pressure is explicitly undefined until #9200 defines it.
    expect(view.facts.effective_pressure.state).toBe("not_yet_defined_by_9200");
  });

  test("github_updated_at_is_carried_as_a_fact_with_provenance", () => {
    // MOB-01 F1 (#9468 follow-up): the issue/PR updated_at rides the
    // read model so MOB-03 recent/cold_backlog are decidable.
    const view = projectWorkView({
      ...base,
      github_updated_at: { value: GEN, source: "github", revision: "sha-2", observed_at: GEN },
    });
    expect(view.facts.github_updated_at).toMatchObject({ value: GEN, source: "github", revision: "sha-2" });
    expect(view.freshness.facets.github_updated_at).toBe("live");
    // Absent stays absent, never zero or epoch.
    const absent = projectWorkView(base);
    expect(absent.facts.github_updated_at).toEqual({ state: "absent", freshness: "absent" });
    // Stale is carried, never zeroed.
    const stale = projectWorkView({
      ...base,
      github_updated_at: { value: GEN, source: "github", freshness: "stale" },
    });
    expect(stale.facts.github_updated_at).toMatchObject({ value: GEN, freshness: "stale" });
  });

  test("stale_and_error_facts_are_not_zeroed", () => {
    const stale = projectWorkView({
      ...base,
      intrinsic_urgency: { value: "450", source: "fleet-policy", freshness: "stale" },
    });
    expect(stale.facts.intrinsic_urgency).toMatchObject({ value: "450", freshness: "stale" });
    expect(stale.freshness.state).toBe("stale");
    const err = projectWorkView({
      ...base,
      intrinsic_urgency: { value: "450", source: "fleet-policy", freshness: "error" },
    });
    expect(err.facts.intrinsic_urgency.state).toBe("error");
    expect(err.freshness.state).toBe("error");
  });

  test("github_labels_are_carried_as_a_fact_with_provenance", () => {
    // MOB-01 F2 (#9468 follow-up): issue/PR labels ride the read model
    // so MOB-03 needs_triage is decidable.
    const view = projectWorkView({
      ...base,
      github_labels: { value: ["needs-triage", "kind/design"], source: "github", revision: "sha-3", observed_at: GEN },
    });
    expect(view.facts.github_labels).toMatchObject({
      value: ["needs-triage", "kind/design"],
      source: "github",
      revision: "sha-3",
    });
    expect(view.freshness.facets.github_labels).toBe("live");
    // Absent stays absent, never an empty list.
    const absent = projectWorkView(base);
    expect(absent.facts.github_labels).toEqual({ state: "absent", freshness: "absent" });
    // Stale is carried, never zeroed.
    const stale = projectWorkView({
      ...base,
      github_labels: { value: ["needs-triage"], source: "github", freshness: "stale" },
    });
    expect(stale.facts.github_labels).toMatchObject({ value: ["needs-triage"], freshness: "stale" });
  });

  test("equal_number_refs_under_different_repositories_do_not_merge", () => {
    const view = projectWorkView({
      ...base,
      source_refs: [
        { kind: "github_issue", repository_id: "111", resource_id: "42" },
        { kind: "github_issue", repository_id: "222", resource_id: "42" },
        { kind: "github_issue", repository_id: "111", resource_id: "42" },
      ],
    });
    expect(view.source_refs).toHaveLength(2);
  });

  test("hierarchy_and_hard_dependencies_stay_distinct", () => {
    const view = projectWorkView(
      { ...base, queue: { hard_blocker_refs: ["fleet://work/9"] } },
      { parent_refs: ["fleet://work/1"], advisory_refs: ["fleet://work/2"] },
    );
    expect(view.facts.relations.parent_refs).toEqual(["fleet://work/1"]);
    expect(view.facts.relations.hard_blocker_refs).toEqual(["fleet://work/9"]);
    expect(view.facts.relations.advisory_refs).toEqual(["fleet://work/2"]);
  });
});

describe("column projection matrix (oracle: design §3.1)", () => {
  test("done_requires_verified_terminal_receipt", () => {
    const noReceipt = projectWorkView({ ...base, github_state: { value: "closed", source: "github" } });
    expect(noReceipt.projection.column).not.toBe("Done");
    expect(noReceipt.projection.conflicts.map((c) => c.code)).toContain("completion_unverified");
    const receipt = projectWorkView({
      ...base,
      github_state: { value: "closed", source: "github" },
      completion: { verified_terminal_receipt: true },
    });
    expect(receipt.projection.column).toBe("Done");
  });

  test("held_work_keeps_its_column_despite_a_verified_receipt_per_mob02_r2_r3", () => {
    // MOB-02 R1 requires "no present facet contradicting it" before Done;
    // a parked/blocked queue facet contradicts it, so R2/R3 win over the
    // receipt (policy: projectLifecycleColumn, R1..R3). The receipt is not
    // a promoting input that un-parks or un-blocks work.
    const parkedWithReceipt = projectWorkView({
      ...base,
      github_state: { value: "closed", source: "github" },
      queue: { eligible: true, high_or_above: true, parked: { reason: "waiting on vendor" } },
      completion: { verified_terminal_receipt: true },
    });
    expect(parkedWithReceipt.projection.column).toBe("Parked");
    expect(parkedWithReceipt.projection.reason_codes).toContain("parked_with_reason");
    const blockedWithReceipt = projectWorkView({
      ...base,
      github_state: { value: "closed", source: "github" },
      queue: { eligible: true, high_or_above: true, hard_blocker_refs: ["fleet://work/9"] },
      completion: { verified_terminal_receipt: true },
    });
    expect(blockedWithReceipt.projection.column).toBe("Blocked");
    expect(blockedWithReceipt.projection.reason_codes).toContain("hard_blockers_present");
  });

  test("unverified_terminal_signal_projects_review_per_mob02_r5", () => {
    // MOB-02 R5: terminal signal without a verified receipt is Review
    // with `completion_unverified`, never Done and never Backlog.
    const closed = projectWorkView({ ...base, github_state: { value: "closed", source: "github" } });
    expect(closed.projection.column).toBe("Review");
    expect(closed.projection.reason_codes).toContain("completion_unverified");
    const merged = projectWorkView({ ...base, github_state: { value: "merged", source: "github" } });
    expect(merged.projection.column).toBe("Review");
    expect(merged.projection.conflicts.map((c) => c.code)).toContain("completion_unverified");
  });

  test("parked_and_blocked_are_never_promoted_by_urgency", () => {
    const parked = projectWorkView({
      ...base,
      intrinsic_urgency: { value: "999", source: "fleet-policy" },
      queue: { eligible: true, high_or_above: true, parked: { reason: "waiting on vendor", checkpoint_ref: "cp-1" } },
    });
    expect(parked.projection.column).toBe("Parked");
    const blocked = projectWorkView({
      ...base,
      queue: { eligible: true, high_or_above: true, hard_blocker_refs: ["fleet://work/9"] },
    });
    expect(blocked.projection.column).toBe("Blocked");
    expect(blocked.facts.eligibility.state).toBe("not_eligible");
  });

  test("in_progress_requires_a_fresh_authoritative_claim", () => {
    const staleClaim = projectWorkView({ ...base, claim: { state: "claimed", worker: "lane-1", fresh: false } });
    expect(staleClaim.projection.column).not.toBe("In Progress");
    const freshClaim = projectWorkView({
      ...base,
      claim: { state: "claimed", worker: "lane-1", lane: "xaltha", fresh: true, session_binding: "verified" },
      session: { value: { provider: "opencode", state: "active" }, source: "session-adapter" },
    });
    expect(freshClaim.projection.column).toBe("In Progress");
    expect(freshClaim.facts.claim).toMatchObject({ worker: "lane-1" });
    expect(freshClaim.facts.session).toMatchObject({ value: "opencode:active" });
  });

  test("unverified_session_binding_is_a_conflict_not_a_live_session", () => {
    const view = projectWorkView({
      ...base,
      claim: { state: "claimed", worker: "lane-1", fresh: true, session_binding: "unknown" },
      session: { value: { provider: "slack", state: "posted" }, source: "session-adapter" },
    });
    expect(view.facts.session.state).toBe("binding_unknown");
    expect(view.projection.column).not.toBe("In Progress");
    expect(view.projection.conflicts.map((c) => c.code)).toContain("claimed_binding_unknown");
  });

  test("in_progress_requires_a_fresh_nonterminal_session_readback", () => {
    const claim = { state: "claimed", worker: "lane-1", fresh: true, session_binding: "verified" } as const;
    const cases: WorkProjectionInput[] = [
      { ...base, claim },
      {
        ...base,
        claim,
        session: { value: { provider: "opencode", state: "active" }, source: "session-adapter", freshness: "stale" },
      },
      { ...base, claim, session: { value: { provider: "opencode", state: "terminal" }, source: "session-adapter" } },
    ];
    for (const input of cases) expect(projectWorkView(input).projection.column).not.toBe("In Progress");
  });

  test("ready_requires_eligible_and_high_or_prepared_or_owner_assigned", () => {
    const ready = projectWorkView({ ...base, queue: { eligible: true, high_or_above: true } });
    expect(ready.projection.column).toBe("Ready");
    const merelyEligible = projectWorkView({ ...base, queue: { eligible: true } });
    expect(merelyEligible.projection.column).toBe("Backlog");
    const prepared = projectWorkView({ ...base, queue: { eligible: true, explicitly_prepared: true } });
    expect(prepared.projection.column).toBe("Ready");
  });

  test("manual_only_and_do_now_do_not_bypass_hard_gates", () => {
    const manual = projectWorkView({
      ...base,
      dispatch_directive: { value: "do_now", source: "fleet" },
      queue: { eligible: true, high_or_above: true, manual_only: true },
    });
    expect(manual.projection.column).toBe("Backlog");
    expect(manual.facts.eligibility.state).toBe("manual_only");
    // The directive itself is preserved as a fact, not applied as a bypass.
    expect(manual.facts.dispatch_directive).toMatchObject({ value: "do_now" });
  });

  test("projection_is_deterministic", () => {
    const input: WorkProjectionInput = {
      ...base,
      queue: { eligible: true, high_or_above: true, hard_blocker_refs: ["b", "a"] },
      source_refs: [
        { kind: "github_pr", repository_id: "9", resource_id: "2" },
        { kind: "github_issue", repository_id: "9", resource_id: "1" },
      ],
    };
    expect(projectWorkView(input)).toEqual(projectWorkView(input));
    expect(projectWorkView(input).facts.relations.hard_blocker_refs).toEqual(["a", "b"]);
  });

  test("github_author_is_carried_as_fact_with_provenance", () => {
    // MOB-01 F5 (#9468 follow-up): the GitHub issue/PR author rides
    // the read model so MOB-03 owner grouping and saved-filter owner
    // matching are decidable. Omitted = not read (never guessed);
    // stale is carried, never zeroed.
    const view = projectWorkView({
      ...base,
      github_author: { value: "octocat", source: "github", revision: "sha-1", observed_at: GEN },
    });
    expect(view.facts.github_author).toMatchObject({ value: "octocat", source: "github", revision: "sha-1" });
    expect(view.freshness.facets.github_author).toBe("live");
    // Absent stays absent, never guessed.
    const absent = projectWorkView(base);
    expect(absent.facts.github_author).toEqual({ state: "absent", freshness: "absent" });
    // Stale is carried, never zeroed.
    const stale = projectWorkView({
      ...base,
      github_author: { value: "octocat", source: "github", freshness: "stale" },
    });
    expect(stale.facts.github_author).toMatchObject({ value: "octocat", freshness: "stale" });
  });

  test("project_area_and_horizon_are_carried_as_facts_with_provenance", () => {
    // MOB-01 F3 (#9468 follow-up): the Project Area/Horizon
    // single-selects ride the read model so MOB-03 triage is
    // decidable. Explicit null = read on the board and empty (never
    // zeroed, never guessed); omitted = not read.
    const view = projectWorkView({
      ...base,
      project_area: { value: "PM Stack", source: "github_project_4", revision: "fv-1", observed_at: GEN },
      project_horizon: { value: null, source: "github_project_4", observed_at: GEN },
    });
    expect(view.facts.project_area).toMatchObject({ value: "PM Stack", source: "github_project_4", revision: "fv-1" });
    expect(view.facts.project_horizon).toMatchObject({ value: null, source: "github_project_4" });
    expect(view.freshness.facets.project_area).toBe("live");
    expect(view.freshness.facets.project_horizon).toBe("live");
    // Absent stays absent, never guessed.
    const absent = projectWorkView(base);
    expect(absent.facts.project_area).toEqual({ state: "absent", freshness: "absent" });
    expect(absent.facts.project_horizon).toEqual({ state: "absent", freshness: "absent" });
    // Stale is carried, never zeroed.
    const stale = projectWorkView({
      ...base,
      project_area: { value: "PM Stack", source: "github_project_4", freshness: "stale" },
    });
    expect(stale.facts.project_area).toMatchObject({ value: "PM Stack", freshness: "stale" });
  });
});

describe("mob02 wiring (#9469 remainder): column and claim come from the lifecycle policy", () => {
  test("projection_matches_projectLifecycleColumn_on_the_matrix", () => {
    const cases: WorkProjectionInput[] = [
      base,
      { ...base, github_state: { value: "closed", source: "github" } },
      { ...base, github_state: { value: "closed", source: "github" }, completion: { verified_terminal_receipt: true } },
      { ...base, queue: { eligible: true, high_or_above: true, parked: { reason: "waiting on vendor" } } },
      { ...base, queue: { eligible: true, hard_blocker_refs: ["fleet://work/9"] } },
      { ...base, queue: { eligible: true, high_or_above: true } },
      { ...base, queue: { eligible: true } },
      {
        ...base,
        queue: { eligible: true, manual_only: true },
        dispatch_directive: { value: "do_now", source: "fleet" },
      },
      { ...base, triage_required: true },
      {
        ...base,
        claim: { state: "claimed", worker: "lane-1", fresh: true, session_binding: "verified" },
        session: { value: { provider: "opencode", state: "active" }, source: "session-adapter" },
      },
      {
        ...base,
        claim: { state: "claimed", worker: "lane-1", fresh: true, session_binding: "unknown" },
        session: { value: { provider: "slack", state: "posted" }, source: "session-adapter" },
      },
    ];
    for (const input of cases) {
      const policy = projectLifecycleColumn(buildLifecycleEvidence(input), {
        now: GEN,
        stale_after_ms: LIFECYCLE_STALE_AFTER_MS,
      });
      const view = projectWorkView(input);
      expect(view.projection.column).toBe(policy.column ?? "Backlog");
      expect(view.projection.reason_codes).toEqual(policy.reason_codes);
    }
  });

  test("build_lifecycle_evidence_maps_the_existing_projection_facets", () => {
    const ev = buildLifecycleEvidence({
      ...base,
      queue: { eligible: true, high_or_above: true, parked: { reason: "waiting on vendor", checkpoint_ref: "cp-1" } },
      claim: { state: "claimed", worker: "lane-1", lane: "xaltha", fresh: true, session_binding: "verified" },
      session: { value: { provider: "opencode", state: "active" }, source: "session-adapter" },
      github_state: { value: "open", source: "github" },
      completion: { verified_terminal_receipt: false },
      triage_required: false,
    });
    // Held wins the stored broker status even over a live claim (R2/R3).
    expect(ev.broker.state).toBe("present");
    if (ev.broker.state === "present" && ev.broker.value) {
      expect(ev.broker.value.status).toBe("parked");
      expect(ev.broker.value.park?.reason).toBe("waiting on vendor");
      expect(ev.broker.value.park?.checkpoint_ref).toBe("cp-1");
      expect(ev.broker.value.worker_id).toBe("lane-1");
      // A fresh claim is encoded as a lease live at the read (record §3.1 step 3).
      expect(Date.parse(ev.broker.value.lease_until ?? "")).toBeGreaterThan(Date.parse(GEN));
      expect(ev.broker.value.binding.progress_session_id).toBe("projection-session:opencode");
    }
    expect(ev.sessions.state).toBe("present");
    if (ev.sessions.state === "present") {
      expect(ev.sessions.value[0]?.bound_work).toEqual({ authority_id: "fleet-authority", work_id: "9468" });
      expect(ev.sessions.value[0]?.state).toBe("active");
    }
    expect(ev.remote.state === "present" && ev.remote.value.issue_state).toBe("open");
    expect(ev.policy.high_or_above.state === "present" && ev.policy.high_or_above.value).toBe(true);
    expect(ev.policy.triage_required.state === "present" && ev.policy.triage_required.value).toBe(false);
    expect(ev.completion.state === "present" && ev.completion.value.verified_terminal_receipt).toBe(false);
  });

  test("triage_precedes_ready_per_the_record_precedence", () => {
    // Record precedence (MOB-02): Triage (R6) fires before Ready (R7);
    // the pre-wiring inline projection had them the other way round.
    const view = projectWorkView({
      ...base,
      queue: { eligible: true, high_or_above: true },
      triage_required: true,
    });
    expect(view.projection.column).toBe("Inbox/Triage");
    expect(view.projection.reason_codes).toContain("triage_required");
  });
});
