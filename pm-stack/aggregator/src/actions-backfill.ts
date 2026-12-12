import { actionRecordProblem, type ActionsRemote, type DashAction } from "./actions.ts";

export interface ActionsBackfillReport {
  mode: "dry-run" | "apply";
  sourceCount: number;
  alreadyPresent: number;
  imported: number;
  conflictingIds: string[];
  verified: boolean;
}

/** Parse without ActionsStore's quarantine-and-rewrite recovery behavior. */
export function parseActionsBackfillFile(value: unknown): DashAction[] {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error("actions file must be an object envelope");
  }
  const envelope = value as Record<string, unknown>;
  if (envelope.version !== 1 || !Array.isArray(envelope.actions)) {
    throw new Error("actions file must have version 1 and an actions array");
  }

  const ids = new Set<string>();
  return envelope.actions.map((row, index) => {
    const problem = actionRecordProblem(row);
    if (problem) throw new Error(`invalid action at row ${index}: ${problem}`);
    const action = row as DashAction;
    if (ids.has(action.id)) throw new Error(`duplicate action id ${JSON.stringify(action.id)}`);
    ids.add(action.id);

    // The current agg_actions contract has no origin column. Never accept a
    // source record that its row encoder would silently strip.
    if (action.origin !== undefined) {
      throw new Error(
        `action ${JSON.stringify(action.id)} has origin metadata unsupported by the current agg_actions schema`,
      );
    }
    return action;
  });
}

function stableJson(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(stableJson).join(",")}]`;
  if (typeof value !== "object" || value === null) return JSON.stringify(value);
  const record = value as Record<string, unknown>;
  return `{${Object.keys(record)
    .sort()
    .filter((key) => record[key] !== undefined)
    .map((key) => `${JSON.stringify(key)}:${stableJson(record[key])}`)
    .join(",")}}`;
}

function normalizedInstant(value: string | undefined): string | null {
  if (value === undefined) return null;
  const epoch = Date.parse(value);
  if (!Number.isFinite(epoch)) throw new Error("action timestamp is not parseable");
  return new Date(epoch).toISOString();
}

function canonicalAction(action: DashAction): string {
  return stableJson({
    id: action.id,
    clientToken: action.clientToken ?? null,
    kind: action.kind,
    verb: action.verb,
    objectRef: action.objectRef,
    targetRef: action.targetRef ?? null,
    sessionId: action.sessionId ?? null,
    sessionSource: action.sessionSource ?? null,
    payload: action.payload,
    author: action.author,
    createdAt: normalizedInstant(action.createdAt),
    state: action.state,
    appliedAt: normalizedInstant(action.appliedAt),
    appliedByRun: action.appliedByRun ?? null,
    resultNote: action.resultNote ?? null,
    supersedes: action.supersedes ?? null,
    duplicateOf: action.duplicateOf ?? null,
  });
}

export interface ActionsBackfillPlan {
  imports: DashAction[];
  alreadyPresent: number;
  conflictingIds: string[];
}

/** ID-keyed merge oracle: identical rows stay, absent rows append, and
 * different content under one immutable action ID is an all-or-nothing
 * conflict. */
export function planActionsBackfill(
  source: readonly DashAction[],
  existing: readonly DashAction[],
): ActionsBackfillPlan {
  const sourceById = new Map<string, DashAction>();
  for (const row of source) {
    if (sourceById.has(row.id)) throw new Error(`duplicate source action id ${JSON.stringify(row.id)}`);
    sourceById.set(row.id, row);
  }
  const existingById = new Map<string, DashAction>();
  for (const row of existing) {
    if (existingById.has(row.id)) throw new Error(`duplicate remote action id ${JSON.stringify(row.id)}`);
    existingById.set(row.id, row);
  }

  const imports: DashAction[] = [];
  const conflictingIds: string[] = [];
  let alreadyPresent = 0;
  for (const row of source) {
    const current = existingById.get(row.id);
    if (!current) imports.push(row);
    else if (canonicalAction(current) === canonicalAction(row)) alreadyPresent++;
    else conflictingIds.push(row.id);
  }
  return { imports, alreadyPresent, conflictingIds };
}

export async function backfillActionsToRemote(
  source: readonly DashAction[],
  remote: ActionsRemote,
  apply: boolean,
): Promise<ActionsBackfillReport> {
  const initial = planActionsBackfill(source, await remote.loadAll());
  const report: ActionsBackfillReport = {
    mode: apply ? "apply" : "dry-run",
    sourceCount: source.length,
    alreadyPresent: initial.alreadyPresent,
    imported: initial.conflictingIds.length === 0 ? initial.imports.length : 0,
    conflictingIds: initial.conflictingIds,
    verified: false,
  };
  if (initial.conflictingIds.length > 0 || !apply) return report;

  if (initial.imports.length > 0) {
    // agg_actions self-references supersedes/duplicate_of. Insert parents
    // first to satisfy the database's RESTRICT foreign keys.
    const ordered = [...initial.imports].sort((a, b) => Date.parse(a.createdAt) - Date.parse(b.createdAt));
    await remote.saveAll(ordered);
  }
  const verified = planActionsBackfill(source, await remote.loadAll());
  if (verified.conflictingIds.length > 0 || verified.alreadyPresent !== source.length) {
    throw new Error(
      `agg_actions readback mismatch (missing ${source.length - verified.alreadyPresent}, conflicts ${verified.conflictingIds.length})`,
    );
  }
  report.verified = true;
  return report;
}
