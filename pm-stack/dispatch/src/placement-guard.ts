import { spawnSync } from "node:child_process";
import type { ModelRef } from "./validate.ts";

export interface PlacementGuardConfig {
  enabled: boolean;
  executable: string;
  policyFile: string;
  quotaCurrentFile: string;
  /** Steward hard-stop registry (#2732 step 2), consumed by
   * placement-record exactly as the claim path consumes it (#15851):
   * a stopped pool refuses the launch before any session is created. */
  hardStopsFile?: string;
  /** The dispatcher's own default route (PM_DISPATCH_PLACEMENT_DEFAULT_
   * MODEL), resolved BEFORE the guard for launches whose request names
   * no model (#16612 remainder): the guard records the resolved route
   * and the caller pins the session to it, so the record is truthful.
   * Null leaves no-model launches skipped, exactly as before. */
  defaultModel?: ModelRef | null;
  logError?: (line: string) => void;
}

export interface PlacementCommand {
  args: string[];
  input: string;
}

export interface PlacementCommandResult {
  status: number | null;
  stdout: string;
  stderr: string;
  error?: Error;
}

export interface PlacementRequest {
  taskId: number;
  repo: string;
  model: ModelRef | null;
  activeGoAccountLabel?: string;
}

export interface PlacementGuardResult {
  poolId: string;
  sessionModel: ModelRef;
}

const GO_ACCOUNT_SUFFIXES = new Set(["drewrypope", "popesdrew", "developing-today-0", "0x111dev"]);
const POOL_BY_PROVIDER: Readonly<Record<string, string>> = {
  "opencode-go.drewrypope": "opencode-go.drewrypope",
  "opencode-go.popesdrew": "opencode-go.popesdrew",
  "opencode-go.developing-today-0": "opencode-go.developing-today-0",
  "opencode-go.0x111dev": "opencode-go.0x111dev",
  "opencode.drewrypope": "opencode-go.drewrypope",
  "opencode.popesdrew": "opencode-go.popesdrew",
  "opencode.developing-today-0": "opencode-go.developing-today-0",
  "opencode.0x111dev": "opencode-go.0x111dev",
  "cline-pass": "cline-pass",
  // Ported from serviceIdFor in pm-stack/aggregator/src/quota-gather-map.ts
  // (#16612 follow-up): the entries where the provider alone names one
  // pool. _openai is deliberately absent — its pool is credential-split
  // (openaiPoolServiceId) — and stays skipped. antigravity/_antigravity
  // are absent here because their pools are per-model splits; they are
  // resolved by antigravityPoolId below (the antigravityPoolForModel port).
  _muse: "meta",
  meta: "meta",
  opendesign: "opendesign",
  _commandcode: "_commandcode",
};

/** Per-model Antigravity pool, ported from antigravityPoolForModel in
 * pm-stack/aggregator/src/quota-gather-map.ts (#16612 follow-up): the
 * canonical _antigravity provider splits into _antigravity.gemini /
 * _antigravity.claude-gpt and the legacy antigravity provider into
 * antigravity-direct.gemini / antigravity-direct.claude-gpt, split on
 * whether the model id starts with "gemini". Null for other providers. */
export function antigravityPoolId(providerID: string, modelId: string): string | null {
  if (providerID === "_antigravity") {
    return modelId.startsWith("gemini") ? "_antigravity.gemini" : "_antigravity.claude-gpt";
  }
  if (providerID === "antigravity") {
    return modelId.startsWith("gemini") ? "antigravity-direct.gemini" : "antigravity-direct.claude-gpt";
  }
  return null;
}

/** Resolve an explicit model to its quota serviceId and session provider. */
export function placementForModel(model: ModelRef | null, activeGoAccountLabel?: string): PlacementGuardResult | null {
  if (!model) return null;
  if (model.providerID === "opencode-go" || model.providerID === "opencode") {
    if (!activeGoAccountLabel || !GO_ACCOUNT_SUFFIXES.has(activeGoAccountLabel)) {
      throw new Error("placement-record: cannot identify the active OpenCode Go account");
    }
    const poolId = `opencode-go.${activeGoAccountLabel}`;
    const providerPrefix = model.providerID === "opencode" ? "opencode" : "opencode-go";
    return {
      poolId,
      // Bind the session to the account just checked so a concurrent
      // Console-account switch cannot change which quota the session uses.
      sessionModel: { ...model, providerID: `${providerPrefix}.${activeGoAccountLabel}` },
    };
  }
  const splitPoolId = antigravityPoolId(model.providerID, model.id);
  if (splitPoolId) {
    return { poolId: splitPoolId, sessionModel: model };
  }
  if (Object.hasOwn(POOL_BY_PROVIDER, model.providerID)) {
    return { poolId: POOL_BY_PROVIDER[model.providerID]!, sessionModel: model };
  }
  return null;
}

/**
 * Run placement-record before this dispatch creates an OpenCode session.
 * This wiring covers explicit Go/Zen account routes, a bare Go route
 * resolved to its active account, ClinePass hints, the unambiguous
 * serviceIdFor ports (Meta, OpenDesign, CommandCode), and the per-model
 * Antigravity split (antigravityPoolId). Credential-split
 * (_openai) providers and unknown routes stay skipped (their seatings carry the
 * countable skipped trace below, because placement-record truthfully
 * cannot record a pool-drawn option without naming its pool). A launch
 * with no model in its request resolves the dispatcher's configured
 * default route (config.defaultModel) before the guard runs, so it is
 * recorded — and seated on — that route; with no default configured it
 * stays skipped like an unknown route.
 *
 * Every record the helper emits is written to the dispatcher log as a
 * single `placement-record: {json}` line carrying the #4986 record
 * fields (option, rule, pool_read_at, supervision) — #16612, the
 * OpenChamber dispatcher half of #4986 acceptance item 2. A successful
 * helper run whose record lacks any of those fields fails the launch:
 * an incomplete record is not a record.
 */
export function enforcePlacementGuard(
  config: PlacementGuardConfig,
  request: PlacementRequest,
  run: (command: PlacementCommand) => PlacementCommandResult = (command) =>
    runPlacementCommand(config.executable, command),
): PlacementGuardResult | null {
  if (!config.enabled) return null;
  const log = config.logError ?? console.error;
  // Unguarded seatings leave a countable trace so the steward can score
  // guard coverage from the dispatcher log instead of reconstructing it
  // from quota archaeology (issue #2732, acceptance 2).
  // Resolve the dispatcher's default route BEFORE the guard (#16612):
  // a no-model launch otherwise picks its route downstream, where no
  // record can name its pool. The resolved model is what the caller
  // seats the session on (via the returned placement), so the record
  // below describes the launch that actually happens.
  const model = request.model ?? config.defaultModel ?? null;
  if (!model) {
    log(
      `placement-guard: skipped: no model in request (default route unresolved) for queue task ${request.taskId} / ${request.repo}`,
    );
    return null;
  }
  if (!request.model) {
    log(
      `placement-guard: default route resolved to ${model.providerID}/${model.id} for queue task ${request.taskId} / ${request.repo}`,
    );
  }
  const placement = placementForModel(model, request.activeGoAccountLabel);
  if (!placement) {
    log(
      `placement-guard: skipped: provider ${model.providerID} has no pool mapping for queue task ${request.taskId} / ${request.repo}`,
    );
    return null;
  }
  if (!config.policyFile.trim()) throw new Error("placement-record: policy file is not configured");
  if (!config.quotaCurrentFile.trim()) throw new Error("placement-record: quota-current file is not configured");

  const args = [
    "--policy",
    config.policyFile,
    "--answers",
    "/dev/stdin",
    "--quota-current",
    config.quotaCurrentFile,
    "--pool",
    placement.poolId,
  ];
  if (config.hardStopsFile?.trim()) args.push("--hard-stops", config.hardStopsFile);
  const command: PlacementCommand = {
    args,
    input: JSON.stringify({
      task: `queue task ${request.taskId} / ${request.repo}`,
      // pm-dispatch runs on the laptop and launches the default R4
      // OpenCode-session option. The local-state guard excludes only the
      // options documented by R2; it does not bypass the monthly guard.
      q2_needs_local_or_secrets: true,
    }),
  };
  const result = run(command);
  const stderr = result.stderr.trim();
  if (result.error || result.status !== 0) {
    const detail = stderr || result.error?.message || `exited with status ${String(result.status)}`;
    const line = detail.startsWith("placement-record:") ? detail : `placement-record: ${detail}`;
    (config.logError ?? console.error)(line);
    throw new Error(line);
  }

  let record: unknown;
  try {
    record = JSON.parse(result.stdout);
  } catch {
    throw new Error("placement-record: successful result was not valid JSON");
  }
  if (
    record === null ||
    typeof record !== "object" ||
    (record as { option?: unknown }).option !== "opencode-session" ||
    (record as { rule?: unknown }).rule !== "R4"
  ) {
    throw new Error("placement-record: expected the default R4 opencode-session record");
  }
  const poolReadAt = (record as { pool_read_at?: unknown }).pool_read_at;
  const supervision = (record as { supervision?: unknown }).supervision;
  if (
    typeof poolReadAt !== "string" ||
    poolReadAt.trim() === "" ||
    typeof supervision !== "string" ||
    supervision.trim() === ""
  ) {
    throw new Error("placement-record: record is missing pool_read_at or supervision");
  }
  // The record itself lands in the dispatcher log (#16612): the weekly
  // audit reads option / rule / pool_read_at / supervision from here,
  // the same fields the claim path logs for its records (#15851).
  log(`placement-record: ${JSON.stringify(record)}`);
  if ((record as { b4_unknown_read_relied_on?: unknown }).b4_unknown_read_relied_on === true) {
    const b4Line = stderr.startsWith("placement-record: B4")
      ? stderr
      : `placement-record: B4 last-known quota relied on for pool ${JSON.stringify(placement.poolId)}`;
    (config.logError ?? console.error)(b4Line);
  }
  return placement;
}

function runPlacementCommand(executable: string, command: PlacementCommand): PlacementCommandResult {
  const result = spawnSync(executable, command.args, {
    encoding: "utf8",
    input: command.input,
    maxBuffer: 256 * 1024,
  });
  return {
    status: result.status,
    stdout: result.stdout ?? "",
    stderr: result.stderr ?? "",
    ...(result.error ? { error: result.error } : {}),
  };
}
