// Versioned canonical work read model and provenance (#9468, MOB-01 of
// the #9201 PM projection design, §3.1). One projection over the
// existing fleet-feed / PM Stack sources — no new database, no second
// Project writer, no policy in the client.
//
// Every fact in a `pm_work_view/v1` carries its source, revision and
// freshness, or an explicit absent / stale / error state. An absent
// dimension is absent: never zero, never guessed from a label, never
// synthesized from another score. Stale and errored inputs are carried
// as stale/error facts, not collapsed to zero or dropped.
//
// Identity is the shared `(authority_id, work_id)` pair plus stable
// provider source refs (kind + repository_id + resource_id). A GitHub
// `owner/repo#number` locator is display/input only: two refs with the
// same resource number under different repository ids are different
// work sources and never merge.
//
// The board column is a projection with an explanation (reason codes
// and conflicts), not an authoritative writable lifecycle enum. The
// underlying GitHub, queue, claim/lease, session, Project and dispatch
// facets stay separate in `facts`, so a lossy column mapping is always
// explainable from the view itself.
//
// MOB-02 wiring (#9469 remainder): the column, its reason codes and
// conflicts, and the claim fact come from the merged lifecycle policy
// (`work-lifecycle-policy.ts`, #15697) — `buildLifecycleEvidence` maps
// this projection's existing input facets onto `LifecycleEvidence`,
// and `projectWorkView` reports `projectLifecycleColumn`'s verdict.
// The projection keeps no second precedence implementation.

import {
  projectLifecycleColumn,
  toClaimInput,
  type BrokerTaskRead,
  type LifecycleEvidence,
  type LifecyclePolicyOptions,
  type Read,
  type RemoteRead,
  type SessionReadback,
} from "./work-lifecycle-policy.ts";

export const WORK_VIEW_SCHEMA_VERSION = "pm_work_view/v1";

/** Staleness bounds handed to the MOB-02 policy. Broker/session bounds
 *  follow the five-minute source-read default in design §11 Q1 (#9469).
 *  The policy itself reads no clock and no config. */
export const LIFECYCLE_STALE_AFTER_MS: LifecyclePolicyOptions["stale_after_ms"] = {
  fleet_broker: 5 * 60_000,
  session_adapter: 5 * 60_000,
  github: 15 * 60_000,
  project: 15 * 60_000,
  policy: 15 * 60_000,
};

export type FactFreshness = "live" | "stale" | "error" | "absent";

/** One sourced input dimension. Omit the whole field for "absent". */
export interface Sourced<T> {
  value: T;
  source: string;
  revision?: string;
  observed_at?: string;
  /** Defaults to "live". "stale"/"error" keep the value visible but
   *  mark the fact; they never rewrite it to zero. */
  freshness?: Exclude<FactFreshness, "absent">;
}

export interface SourceRef {
  kind: string;
  repository_id: string;
  resource_id: string;
}

export type Fact<T> =
  | {
      value: T;
      source: string;
      revision?: string;
      observed_at?: string;
      freshness: "live" | "stale";
      /** Present facts carry no state marker; the state variants below
       *  are the ones with something to say. Declared here so `.state`
       *  is readable on the union without narrowing first. */
      state?: undefined;
    }
  | { state: "absent"; freshness: "absent" }
  | { state: "error"; source: string; revision?: string; freshness: "error" }
  | { state: string; freshness: "live" };

export interface ClaimInput {
  state: "unclaimed" | "claimed";
  worker?: string;
  lane?: string;
  /** A claim counts toward In Progress only when the authoritative
   *  claim read is fresh AND the adapter readback verifies the task/session
   *  binding. A label, queue row, dispatch intent or session shell alone
   *  is not proof of active execution. */
  fresh?: boolean;
  /** Session is displayed as bound only when readback confirms the
   *  task/session binding. */
  session_binding?: "verified" | "unknown";
}

export interface WorkProjectionInput {
  work: { authority_id: string; work_id: string };
  generated_at: string;
  /** Observation time of the source broker read supplying queue/claim.
   *  Preserve across cached/delayed projections; never use generated_at.
   *  Missing/invalid timestamps retain evidence but cannot promote work. */
  broker_observed_at?: string;
  source_refs?: SourceRef[];
  revisions?: {
    fleet_work_version?: string;
    github_revision?: string;
    project_revision?: string;
    activity_snapshot_ref?: string;
  };
  intrinsic_urgency?: Sourced<string>;
  importance?: Sourced<string>;
  /** Until #9200 defines effective pressure, an absent input projects
   *  the explicit `not_yet_defined_by_9200` state, not a number. */
  effective_pressure?: Sourced<string>;
  dispatch_directive?: Sourced<string>;
  workflow_state?: Sourced<string>;
  project_status?: Sourced<string>;
  github_state?: Sourced<"open" | "closed" | "merged">;
  /** F5 (#9201 MOB-01 slice 5): author identity facet for owner grouping and saved-filter owner. */
  github_author?: Sourced<string>;
  /** Project Area/Horizon single-selects. Explicit null = read on the
   *  board and empty; omitted = not read. Feeds MOB-03 triage (F3). */
  project_area?: Sourced<string | null>;
  project_horizon?: Sourced<string | null>;
  /** Issue/PR updated_at (ISO-8601). Feeds MOB-03 recent/cold_backlog (F1). */
  github_updated_at?: Sourced<string>;
  /** Issue/PR labels. Feeds MOB-03 needs_triage (F2). */
  github_labels?: Sourced<string[]>;
  /** Queue/eligibility facet, from the fleet-queue broker read. */
  queue?: {
    eligible?: boolean;
    hard_blocker_refs?: string[];
    manual_only?: boolean;
    /** Executable High-and-above under #9200. */
    high_or_above?: boolean;
    explicitly_prepared?: boolean;
    owner_assigned?: boolean;
    parked?: { reason: string; checkpoint_ref?: string } | null;
    blocked?: boolean;
  };
  claim?: ClaimInput;
  session?: Sourced<{ provider: string; state: string }> | { state: "none" };
  /** Done requires the designated completion policy's verified
   *  terminal receipt; a closed issue / merged PR / closed queue task
   *  alone never projects Done. */
  completion?: { verified_terminal_receipt: boolean };
  triage_required?: boolean;
}

export type BoardColumn =
  | "Inbox/Triage"
  | "Backlog"
  | "Ready"
  | "In Progress"
  | "Review"
  | "Blocked"
  | "Parked"
  | "Done";

export interface WorkView {
  schema_version: typeof WORK_VIEW_SCHEMA_VERSION;
  generated_at: string;
  work: { authority_id: string; work_id: string };
  source_refs: SourceRef[];
  revisions: NonNullable<WorkProjectionInput["revisions"]>;
  facts: {
    intrinsic_urgency: Fact<string>;
    importance: Fact<string>;
    effective_pressure: Fact<string>;
    dispatch_directive: Fact<string>;
    workflow_state: Fact<string>;
    project: Fact<string>;
    github_state: Fact<string>;
    github_author: Fact<string>;
    project_area: Fact<string | null>;
    project_horizon: Fact<string | null>;
    github_updated_at: Fact<string>;
    github_labels: Fact<string[]>;
    eligibility: Fact<string> & { hard_blocker_refs: string[] };
    claim: Fact<string> & { worker?: string; lane?: string };
    session: Fact<string>;
    relations: {
      parent_refs: string[];
      hard_blocker_refs: string[];
      advisory_refs: string[];
    };
  };
  projection: {
    column: BoardColumn;
    reason_codes: string[];
    conflicts: { code: string; detail: string }[];
  };
  freshness: { state: FactFreshness; facets: Record<string, FactFreshness> };
}

/** The projection input carries no session id; the binding and the
 *  readback are represented with one projection-local id derived from
 *  the session's provider. Whether the binding is *verified* is carried
 *  by `ClaimInput.session_binding` (the caller's readback attestation),
 *  never by the id. */
function projectionSessionId(input: WorkProjectionInput): string | null {
  const s = input.session;
  if (!s || ("state" in s && s.state === "none" && !("value" in s))) return null;
  return `projection-session:${(s as Sourced<{ provider: string }>).value.provider}`;
}

function sourcedRead<T, U>(input: Sourced<T> | undefined, now: string, convert: (value: T) => U): Read<U> {
  if (!input) return { state: "absent", reason: "not_sourced" };
  if (input.freshness === "error") {
    return { state: "error", source: input.source, observed_at: input.observed_at ?? null, error_code: "source_error" };
  }
  const out: Extract<Read<U>, { state: "present" }> = {
    state: "present",
    value: convert(input.value),
    source: input.source,
    observed_at: input.observed_at ?? now,
  };
  if (input.freshness === "stale") out.freshness_hint = "stale";
  return out;
}

function boolRead(value: boolean | undefined, source: string, now: string): Read<boolean> {
  return value === undefined
    ? { state: "absent", reason: "not_sourced" }
    : { state: "present", value, source, observed_at: now };
}

/** Build the MOB-02 `LifecycleEvidence` from the existing projection
 *  input (#9469 wiring remainder). Every mapping is a restatement of a
 *  facet the caller already supplied — nothing is fetched, guessed or
 *  synthesized beyond the two documented encodings:
 *  - queue/claim facets restated as the broker task read: parked and
 *    blocked win the stored status, a claim is `claimed`, a bare queue
 *    facet is `queued`. `ClaimInput.fresh` is the caller's attestation
 *    that the authoritative claim read is fresh, encoded the way the
 *    policy judges liveness (record §3.1 step 3): a lease expiring one
 *    broker bound after the read when fresh, at the read when not.
 *  - the single session facet restated as a one-entry adapter readback
 *    whose `bound_work` names this work exactly when the caller attests
 *    `session_binding: "verified"`. */
export function buildLifecycleEvidence(input: WorkProjectionInput): LifecycleEvidence {
  const now = input.generated_at;
  // Read<T> requires a string. Empty means unknown, which the policy
  // treats as stale; substituting projection time would renew old evidence.
  const brokerObservedAt = input.broker_observed_at ?? "";
  const brokerObservedMs = Date.parse(brokerObservedAt);
  const q = input.queue;
  const c = input.claim;
  const hardBlockers = [...(q?.hard_blocker_refs ?? [])].sort();

  let broker: Read<BrokerTaskRead | null>;
  if (!q && !c) {
    broker = { state: "absent", reason: "not_sourced" };
  } else {
    const status = q?.parked
      ? "parked"
      : q?.blocked === true || hardBlockers.length > 0
        ? "blocked"
        : c?.state === "claimed"
          ? "claimed"
          : "queued";
    // Even a parseable observation can overflow Date when the bound is
    // added. An unrepresentable compatibility lease cannot prove liveness.
    const leaseDate = new Date(brokerObservedMs + LIFECYCLE_STALE_AFTER_MS.fleet_broker);
    const compatibilityLeaseUntil = c?.fresh === true && Number.isFinite(leaseDate.getTime())
      ? leaseDate.toISOString()
      : brokerObservedAt;
    const task: BrokerTaskRead = {
      task_id: input.work.work_id,
      status,
      worker_id: c?.worker ?? null,
      lane_id: c?.lane ?? null,
      lease_until: c?.state === "claimed" ? compatibilityLeaseUntil : null,
      attempts: 0,
      max_attempts: 1,
      manual_only: q?.manual_only === true,
      park: q?.parked
        ? {
            park_kind: null,
            wait_kind: null,
            reason: q.parked.reason,
            checkpoint_ref: q.parked.checkpoint_ref ?? null,
            not_before: null,
          }
        : null,
      block:
        q?.blocked === true || hardBlockers.length > 0
          ? { reason_class: null, blocked_deps: hardBlockers, dep_blocked_until: null }
          : null,
      binding: {
        progress_session_id: c?.state === "claimed" ? projectionSessionId(input) : null,
        ledger_session_id: "not_read",
      },
      eligibility: {
        state:
          q?.manual_only === true
            ? "manual_only"
            : q?.eligible === true && hardBlockers.length === 0
              ? "eligible"
              : "ineligible",
        reason_codes: [],
        hard_blocker_refs: hardBlockers,
      },
    };
    broker = { state: "present", value: task, source: "fleet-queue", observed_at: brokerObservedAt };
  }

  const sessionSourced =
    input.session && "value" in input.session
      ? (input.session as Sourced<{ provider: string; state: string }>)
      : undefined;
  const sessions: Read<SessionReadback[]> = sourcedRead(sessionSourced, now, (v) => {
    const state: SessionReadback["state"] =
      v.state === "terminal"
        ? "terminal"
        : v.state === "active"
          ? "active"
          : v.state === "idle"
            ? "idle"
            : v.state === "awaiting_input"
              ? "awaiting_input"
              : "unknown";
    return [
      {
        session_id: projectionSessionId(input) ?? `projection-session:${v.provider}`,
        provider: v.provider,
        bound_work: input.claim?.session_binding === "verified" ? { ...input.work } : null,
        state,
        last_activity_at: now,
      },
    ];
  });

  const remote: Read<RemoteRead> = sourcedRead(
    input.github_state,
    now,
    (v): RemoteRead =>
      v === "merged"
        ? { issue_state: null, prs: [{ locator: input.work.work_id, state: "merged", draft: false }], follow_ups: [] }
        : { issue_state: v, prs: [], follow_ups: [] },
  );

  return {
    work: input.work,
    broker,
    sessions,
    remote,
    project_status: sourcedRead(input.project_status, now, (v) => v),
    completion:
      input.completion === undefined
        ? { state: "absent", reason: "not_sourced" }
        : {
            state: "present",
            value: { verified_terminal_receipt: input.completion.verified_terminal_receipt, receipt_ref: null },
            source: "completion-policy",
            observed_at: now,
          },
    policy: {
      high_or_above: boolRead(q?.high_or_above, "fleet-queue", brokerObservedAt),
      explicitly_prepared: boolRead(q?.explicitly_prepared, "fleet-queue", brokerObservedAt),
      owner_assigned: boolRead(q?.owner_assigned, "fleet-queue", brokerObservedAt),
      triage_required: boolRead(input.triage_required, "projection-input", now),
    },
    dispatch_directive: sourcedRead(input.dispatch_directive, now, (v) => v),
  };
}

function toFact<T>(input: Sourced<T> | undefined): Fact<T> {
  if (!input) return { state: "absent", freshness: "absent" };
  const freshness = input.freshness ?? "live";
  if (freshness === "error") {
    return { state: "error", source: input.source, revision: input.revision, freshness: "error" };
  }
  return {
    value: input.value,
    source: input.source,
    revision: input.revision,
    observed_at: input.observed_at,
    freshness,
  };
}

function factFreshness(fact: Fact<unknown>): FactFreshness {
  return fact.freshness;
}

const FRESHNESS_RANK: Record<FactFreshness, number> = { live: 0, absent: 1, stale: 2, error: 3 };

export function projectWorkView(
  input: WorkProjectionInput,
  relations: { parent_refs?: string[]; advisory_refs?: string[] } = {},
): WorkView {
  const hardBlockers = [...(input.queue?.hard_blocker_refs ?? [])].sort();
  const reasons = new Set<string>();
  const conflicts: WorkView["projection"]["conflicts"] = [];

  // Facts: provenance per fact, absent stays absent.
  const urgency = toFact(input.intrinsic_urgency);
  const importance = toFact(input.importance);
  const pressure: Fact<string> = input.effective_pressure
    ? toFact(input.effective_pressure)
    : { state: "not_yet_defined_by_9200", freshness: "live" };
  const directive = toFact(input.dispatch_directive);
  const workflow = toFact(input.workflow_state);
  const project = input.project_status
    ? (() => {
        const f = toFact(input.project_status);
        return "value" in f ? { ...f, value: input.project_status!.value } : f;
      })()
    : ({ state: "absent", freshness: "absent" } as Fact<string>);
  const github = toFact(input.github_state);
  const githubAuthor = toFact(input.github_author);
  const projectArea = toFact(input.project_area);
  const projectHorizon = toFact(input.project_horizon);
  const githubUpdatedAt = toFact(input.github_updated_at);
  const githubLabels = toFact(input.github_labels);

  const manualOnly = input.queue?.manual_only === true;
  const eligible = input.queue?.eligible === true && hardBlockers.length === 0;
  const eligibility: WorkView["facts"]["eligibility"] = {
    state: manualOnly ? "manual_only" : eligible ? "eligible" : "not_eligible",
    freshness: "live",
    hard_blocker_refs: hardBlockers,
  };

  // MOB-02 wiring (#9469): the lifecycle policy decides the column,
  // the reason codes, the conflicts and the claim binding from the
  // evidence built out of this input. `facts.claim` is the policy's
  // verdict restated through `toClaimInput`; the session fact is shown
  // as a bound session only when the policy's binding verdict is
  // verified. `do_now` remains a preserved fact, never a bypass: the
  // policy's precedence (held work is never promoted) handles it.
  const lifecycle = projectLifecycleColumn(buildLifecycleEvidence(input), {
    now: input.generated_at,
    stale_after_ms: LIFECYCLE_STALE_AFTER_MS,
  });
  const claimInput = toClaimInput(lifecycle.claim_binding, input.claim?.worker, input.claim?.lane);
  const claim: WorkView["facts"]["claim"] =
    claimInput.state === "claimed"
      ? {
          value: claimInput.fresh ? "claimed" : "claimed_unverified",
          source: "fleet-queue",
          observed_at: input.broker_observed_at,
          freshness: lifecycle.stale_facets.includes("broker") ? "stale" : "live",
          worker: claimInput.worker,
          lane: claimInput.lane,
        }
      : { state: "unclaimed", freshness: "live" };

  let session: Fact<string>;
  if (!input.session || ("state" in input.session && input.session.state === "none" && !("value" in input.session))) {
    session = { state: "none", freshness: "live" };
  } else {
    const s = input.session as Sourced<{ provider: string; state: string }>;
    session =
      lifecycle.claim_binding.session_binding === "verified"
        ? toFact({ ...s, value: `${s.value.provider}:${s.value.state}` })
        : { state: "binding_unknown", freshness: "live" };
    if (lifecycle.claim_binding.session_binding !== "verified") {
      conflicts.push({
        code: "claimed_binding_unknown",
        detail: "session present but the task/session binding is not verified by readback",
      });
    }
  }

  // The v1 view's column is non-nullable; the policy's R0 null (a
  // failed broker read, or nothing sourced at all) surfaces here as
  // Backlog with the policy's own reason codes preserved, so the
  // collapse is visible in the view rather than silent.
  const column: BoardColumn = lifecycle.column ?? "Backlog";
  for (const r of lifecycle.reason_codes) reasons.add(r);
  for (const c of lifecycle.conflicts) {
    if (!conflicts.some((x) => x.code === c.code)) conflicts.push({ code: c.code, detail: c.detail });
  }

  // Source refs: dedupe on the stable triple only; equal resource
  // numbers under different repository ids stay distinct.
  const refMap = new Map<string, SourceRef>();
  for (const r of input.source_refs ?? []) {
    refMap.set(`${r.kind}^@${r.repository_id}^@${r.resource_id}`, r);
  }
  const source_refs = [...refMap.values()].sort((a, b) =>
    `${a.kind}:${a.repository_id}:${a.resource_id}`.localeCompare(`${b.kind}:${b.repository_id}:${b.resource_id}`),
  );

  const facetFreshness: Record<string, FactFreshness> = {
    intrinsic_urgency: factFreshness(urgency),
    importance: factFreshness(importance),
    effective_pressure: factFreshness(pressure),
    dispatch_directive: factFreshness(directive),
    workflow_state: factFreshness(workflow),
    project: factFreshness(project),
    github_state: factFreshness(github),
    github_author: factFreshness(githubAuthor),
    project_area: factFreshness(projectArea),
    project_horizon: factFreshness(projectHorizon),
    github_updated_at: factFreshness(githubUpdatedAt),
    github_labels: factFreshness(githubLabels),
  };
  const overall = Object.values(facetFreshness).reduce<FactFreshness>(
    (worst, f) => (FRESHNESS_RANK[f] > FRESHNESS_RANK[worst] ? f : worst),
    "live",
  );

  return {
    schema_version: WORK_VIEW_SCHEMA_VERSION,
    generated_at: input.generated_at,
    work: input.work,
    source_refs,
    revisions: input.revisions ?? {},
    facts: {
      intrinsic_urgency: urgency,
      importance,
      effective_pressure: pressure,
      dispatch_directive: directive,
      workflow_state: workflow,
      project,
      github_state: github,
      github_author: githubAuthor,
      project_area: projectArea,
      project_horizon: projectHorizon,
      github_updated_at: githubUpdatedAt,
      github_labels: githubLabels,
      eligibility,
      claim,
      session,
      relations: {
        parent_refs: [...(relations.parent_refs ?? [])].sort(),
        hard_blocker_refs: hardBlockers,
        advisory_refs: [...(relations.advisory_refs ?? [])].sort(),
      },
    },
    projection: {
      column,
      reason_codes: [...reasons].sort(),
      conflicts: conflicts.sort((a, b) => a.code.localeCompare(b.code)),
    },
    freshness: { state: overall, facets: facetFreshness },
  };
}
