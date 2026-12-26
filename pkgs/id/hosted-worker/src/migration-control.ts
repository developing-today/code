export type Jurisdiction = "us" | "eu";

export interface DirectoryRoute {
  activeJurisdiction: Jurisdiction;
  routingEpoch: number;
}

export interface MigrationState {
  migrationId: string;
  sourceJurisdiction: Jurisdiction;
  targetJurisdiction: Jurisdiction;
  activeJurisdiction: Jurisdiction;
  routingEpoch: number;
  phase: "pending" | "frozen" | "verified" | "switched" | "active" | "aborted";
  sourceFrozen: boolean;
  targetServing: boolean;
}

export type MigrationEvent =
  | { type: "freeze-acknowledged" }
  | { type: "snapshot-verified" }
  | { type: "switch" }
  | { type: "activate-target" }
  | { type: "abort" };

export class MigrationTransitionError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "MigrationTransitionError";
  }
}

function isJurisdiction(value: unknown): value is Jurisdiction {
  return value === "us" || value === "eu";
}

export function beginMigration(
  directory: DirectoryRoute,
  request: { migrationId: string; targetJurisdiction: Jurisdiction },
): MigrationState {
  if (!request.migrationId || request.migrationId.trim() === "") {
    throw new MigrationTransitionError("migration ID must not be empty");
  }
  if (!isJurisdiction(directory.activeJurisdiction) || !isJurisdiction(request.targetJurisdiction)) {
    throw new MigrationTransitionError("invalid migration jurisdiction");
  }
  if (directory.activeJurisdiction === request.targetJurisdiction) {
    throw new MigrationTransitionError("target jurisdiction must differ from source");
  }
  if (!Number.isSafeInteger(directory.routingEpoch) || directory.routingEpoch < 0) {
    throw new MigrationTransitionError("routing epoch must be a non-negative safe integer");
  }
  if (directory.routingEpoch === Number.MAX_SAFE_INTEGER) {
    throw new MigrationTransitionError("routing epoch cannot advance safely");
  }

  return {
    migrationId: request.migrationId,
    sourceJurisdiction: directory.activeJurisdiction,
    targetJurisdiction: request.targetJurisdiction,
    activeJurisdiction: directory.activeJurisdiction,
    routingEpoch: directory.routingEpoch + 1,
    phase: "pending",
    sourceFrozen: false,
    targetServing: false,
  };
}

function assertState(state: MigrationState): void {
  if (
    !state.migrationId ||
    state.migrationId.trim() === "" ||
    !isJurisdiction(state.sourceJurisdiction) ||
    !isJurisdiction(state.targetJurisdiction) ||
    state.sourceJurisdiction === state.targetJurisdiction
  ) {
    throw new MigrationTransitionError("invalid migration identity");
  }
  if (!Number.isSafeInteger(state.routingEpoch) || state.routingEpoch < 1) {
    throw new MigrationTransitionError("routing epoch must be a positive safe integer");
  }

  let active: Jurisdiction;
  let frozen: boolean;
  let serving: boolean;
  switch (state.phase) {
    case "pending":
    case "aborted":
      active = state.sourceJurisdiction;
      frozen = false;
      serving = false;
      break;
    case "frozen":
    case "verified":
      active = state.sourceJurisdiction;
      frozen = true;
      serving = false;
      break;
    case "switched":
      active = state.targetJurisdiction;
      frozen = true;
      serving = false;
      break;
    case "active":
      active = state.targetJurisdiction;
      frozen = true;
      serving = true;
      break;
    default:
      throw new MigrationTransitionError(`unknown migration phase ${String(state.phase)}`);
  }
  if (state.activeJurisdiction !== active || state.sourceFrozen !== frozen || state.targetServing !== serving) {
    throw new MigrationTransitionError(`state invariants do not hold for phase ${state.phase}`);
  }
}

export function transitionMigration(state: MigrationState, event: MigrationEvent): MigrationState {
  assertState(state);

  switch (event.type) {
    case "freeze-acknowledged":
      if (state.phase !== "pending") {
        throw new MigrationTransitionError(`cannot acknowledge freeze during ${state.phase}`);
      }
      return { ...state, phase: "frozen", sourceFrozen: true };
    case "snapshot-verified":
      if (state.phase !== "frozen") {
        throw new MigrationTransitionError(`cannot verify snapshot during ${state.phase}`);
      }
      return { ...state, phase: "verified" };
    case "switch":
      if (state.phase !== "verified") {
        throw new MigrationTransitionError(`cannot switch during ${state.phase}`);
      }
      if (state.routingEpoch === Number.MAX_SAFE_INTEGER) {
        throw new MigrationTransitionError("routing epoch cannot advance safely");
      }
      return {
        ...state,
        activeJurisdiction: state.targetJurisdiction,
        routingEpoch: state.routingEpoch + 1,
        phase: "switched",
      };
    case "activate-target":
      if (state.phase !== "switched") {
        throw new MigrationTransitionError(`cannot activate target during ${state.phase}`);
      }
      return { ...state, phase: "active", targetServing: true };
    case "abort":
      if (state.phase !== "pending" && state.phase !== "frozen" && state.phase !== "verified") {
        throw new MigrationTransitionError("cannot abort after switch");
      }
      if (state.routingEpoch === Number.MAX_SAFE_INTEGER) {
        throw new MigrationTransitionError("routing epoch cannot advance safely");
      }
      return {
        ...state,
        activeJurisdiction: state.sourceJurisdiction,
        routingEpoch: state.routingEpoch + 1,
        phase: "aborted",
        sourceFrozen: false,
        targetServing: false,
      };
    default:
      throw new MigrationTransitionError(`unknown migration event ${String((event as { type?: unknown })?.type)}`);
  }
}
export interface MigrationFleetSummary {
  total: number;
  active: number;
  inFlight: number;
  aborted: number;
  frozenCount: number;
  targetServingCount: number;
  byPhase: Record<MigrationState["phase"], number>;
  maxRoutingEpoch: number;
}

/** Whether a migration has reached a terminal phase (`active` or `aborted`). */
export function isTerminalMigrationPhase(phase: MigrationState["phase"]): boolean {
  return phase === "active" || phase === "aborted";
}

/** Pure non-throwing check for whether a migration state can still be aborted safely. */
export function canAbortMigration(state: MigrationState): boolean {
  return (
    (state.phase === "pending" || state.phase === "frozen" || state.phase === "verified") &&
    Number.isSafeInteger(state.routingEpoch) &&
    state.routingEpoch >= 1 &&
    state.routingEpoch < Number.MAX_SAFE_INTEGER
  );
}

/** Valid next event types permitted from `state`, respecting epoch-advance headroom. */
export function allowedMigrationEvents(state: MigrationState): readonly MigrationEvent["type"][] {
  assertState(state);
  const canAdvanceEpoch = state.routingEpoch < Number.MAX_SAFE_INTEGER;
  switch (state.phase) {
    case "pending":
      return canAdvanceEpoch ? ["freeze-acknowledged", "abort"] : ["freeze-acknowledged"];
    case "frozen":
      return canAdvanceEpoch ? ["snapshot-verified", "abort"] : ["snapshot-verified"];
    case "verified":
      return canAdvanceEpoch ? ["switch", "abort"] : [];
    case "switched":
      return ["activate-target"];
    case "active":
    case "aborted":
      return [];
  }
}

/** Deterministically fold a sequence of migration events from a validated initial state. */
export function applyMigrationEvents(
  initial: MigrationState,
  events: readonly MigrationEvent[],
): MigrationState {
  assertState(initial);
  let current = initial;
  for (const event of events) {
    current = transitionMigration(current, event);
  }
  return current;
}

/** Single-pass O(n) observability rollup across a fleet of tenant migration states. */
export function summarizeMigrations(states: Iterable<MigrationState>): MigrationFleetSummary {
  const byPhase: Record<MigrationState["phase"], number> = {
    pending: 0,
    frozen: 0,
    verified: 0,
    switched: 0,
    active: 0,
    aborted: 0,
  };
  let total = 0;
  let active = 0;
  let inFlight = 0;
  let aborted = 0;
  let frozenCount = 0;
  let targetServingCount = 0;
  let maxRoutingEpoch = 0;

  for (const state of states) {
    assertState(state);
    total += 1;
    byPhase[state.phase] += 1;
    if (state.phase === "active") {
      active += 1;
    } else if (state.phase === "aborted") {
      aborted += 1;
    } else {
      inFlight += 1;
    }
    if (state.sourceFrozen) frozenCount += 1;
    if (state.targetServing) targetServingCount += 1;
    if (state.routingEpoch > maxRoutingEpoch) maxRoutingEpoch = state.routingEpoch;
  }

  return {
    total,
    active,
    inFlight,
    aborted,
    frozenCount,
    targetServingCount,
    byPhase,
    maxRoutingEpoch,
  };
}

/** Projects a validated migration state onto its current directory routing entry. */
export function toDirectoryRoute(state: MigrationState): DirectoryRoute {
  assertState(state);
  return {
    activeJurisdiction: state.activeJurisdiction,
    routingEpoch: state.routingEpoch,
  };
}
