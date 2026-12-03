// Request validation helpers: priority mapping, model parsing, and the
// body validators for POST /v1/sessions and POST /v1/tasks. Pure functions —
// unit-tested without a server.

import { lstatSync, readlinkSync, realpathSync } from "node:fs";

export class ValidationError extends Error {
  status = 400;
}

/** The queue's priority scale (#19177: the dense 1-9 scale Drew
 * ordered 2026-12-03, replacing the sparse trailing-zero scale).
 * Lower claims sooner: 1 critical, 2 high, 4-5 normal, 7-9 low.
 * The ratified band values expedite=1 and next-up=2 coincide with
 * scale values on the dense scale and are preserved losslessly
 * (DST-02, #9452). */
export const PRIORITY_SCALE = [1, 2, 3, 4, 5, 6, 7, 8, 9] as const;

/** Ratified priority band values preserved exactly and never aliased to
 * another scale value by snapping (#9452 DST-02); on the #19177 dense
 * scale these are expedite=1 and next-up=2. */
export const RATIFIED_BAND_VALUES = [1, 2] as const;

export const PRIORITY_NAMES: Record<string, number> = {
  critical: 1,
  high: 2,
  normal: 4,
  low: 7,
};

const DEFAULT_PRIORITY = 4;

function isRatifiedBandValue(input: number): boolean {
  return (RATIFIED_BAND_VALUES as readonly number[]).includes(input);
}

/**
 * Resolve a request priority (integer 1-9, its decimal string, a scale name, or absent) to a
 * queue priority value. Scale values and the ratified band values (expedite=1, next-up=2)
 * pass through exactly (lossless, never aliased). Other out-of-range integers are REJECTED
 * with a 400, never snapped: the shared fleet.queue v2 profile contract (#19177, #9199) is
 * identical at every producer boundary — the Rust profile rejects with
 * PriorityError::OffProfile and the packet validator rejects off-scale values, so this
 * dispatch adapter rejects too. Anything else is a 400.
 */
export function resolvePriority(input: unknown): number {
  if (input === undefined || input === null) return DEFAULT_PRIORITY;
  if (typeof input === "string") {
    // Own-key guard (#2757, Phase 3 of #2792): PRIORITY_NAMES is a plain
    // object, so an unguarded lookup returns inherited members for
    // prototype spellings - 'constructor' yielded the Object constructor
    // function and '__proto__' Object.prototype, both non-numbers that
    // then flowed toward Packet.priority / p_priority. Object.hasOwn
    // restricts the lookup to the four real names; every other string
    // takes the same documented 400 as any unknown name.
    const key = input.trim().toLowerCase();
    // Composite action inputs arrive as strings; use the same validation
    // as JSON numbers without accepting JavaScript coercion syntax.
    if (/^[+-]?\d+$/.test(key)) return resolvePriority(Number(key));
    if (!Object.hasOwn(PRIORITY_NAMES, key)) {
      throw new ValidationError(
        `priority: unknown name ${JSON.stringify(input)} (use critical|high|normal|low or a number 1-9)`,
      );
    }
    return PRIORITY_NAMES[key];
  }
  if (typeof input === "number" && Number.isInteger(input)) {
    if (isRatifiedBandValue(input)) return input;
    if ((PRIORITY_SCALE as readonly number[]).includes(input)) return input;
    if (input >= 1 && input <= 99) {
      throw new ValidationError(
        `priority: ${input} is out of range on the fleet.queue v2 profile scale (${PRIORITY_SCALE.join(", ")}); out-of-range values are rejected, never snapped`,
      );
    }
  }
  throw new ValidationError(`priority: must be a name (critical|high|normal|low) or an integer 1-9`);
}

export interface ModelRef {
  providerID: string;
  id: string;
}

/**
 * Parse a model hint: "provider/model" (split on the FIRST slash, so model
 * ids may themselves contain slashes) or an object {providerID, id}
 * ({provider, model} also accepted). Returns null when absent.
 */
export function parseModel(input: unknown): ModelRef | null {
  if (input === undefined || input === null) return null;
  if (typeof input === "string") {
    const t = input.trim();
    const slash = t.indexOf("/");
    if (slash <= 0 || slash === t.length - 1) {
      throw new ValidationError(`model: string form must be "provider/model", got ${JSON.stringify(input)}`);
    }
    // Hold the string form to the same standard as the object form below:
    // each segment is trimmed, and an empty segment after trimming is
    // rejected. A hint like "anthropic / claude-sonnet" must not launch a
    // session against a provider named "anthropic ".
    const providerID = t.slice(0, slash).trim();
    const id = t.slice(slash + 1).trim();
    if (!providerID || !id) {
      throw new ValidationError(`model: string form must be "provider/model", got ${JSON.stringify(input)}`);
    }
    return { providerID, id };
  }
  if (typeof input === "object") {
    const o = input as Record<string, unknown>;
    const providerID = o.providerID ?? o.provider;
    const id = o.id ?? o.model;
    if (typeof providerID === "string" && providerID.trim() && typeof id === "string" && id.trim()) {
      return { providerID: providerID.trim(), id: id.trim() };
    }
  }
  throw new ValidationError(`model: must be "provider/model" or {providerID, id}`);
}

export const TASK_KINDS = ["pr_shepherd", "triage", "small_fix", "ci_investigation"] as const;
export type TaskKind = (typeof TASK_KINDS)[number];

function reqString(body: Record<string, unknown>, field: string): string {
  const v = body[field];
  if (typeof v !== "string" || !v.trim()) {
    throw new ValidationError(`${field}: required non-empty string`);
  }
  return v.trim();
}

function optString(body: Record<string, unknown>, field: string): string | undefined {
  const v = body[field];
  if (v === undefined || v === null) return undefined;
  if (typeof v !== "string") throw new ValidationError(`${field}: must be a string`);
  return v;
}

/** Like optString, but an empty or whitespace-only string counts as omitted
 * (issue #2664): a blank title must fall back to the prompt-derived title and
 * a blank directory to the repo default, not defeat them with "". */
function optNonBlankString(body: Record<string, unknown>, field: string): string | undefined {
  const v = optString(body, field);
  if (v === undefined) return undefined;
  const t = v.trim();
  return t !== "" ? t : undefined;
}

function optBool(body: Record<string, unknown>, field: string, dflt: boolean): boolean {
  const v = body[field];
  if (v === undefined || v === null) return dflt;
  if (typeof v !== "boolean") throw new ValidationError(`${field}: must be a boolean`);
  return v;
}

export interface SessionRequest {
  repo: string;
  prompt: string;
  title?: string;
  model: ModelRef | null;
  directory?: string;
  priority: number;
  issue: boolean;
  wait: boolean;
  /** Optional originating-context identity (#16909 R2b, option (a)
   * of the design recorded on the issue): when the caller supplies
   * one, pm-dispatch records the OpenClaw origination mapping for
   * the launched session; when absent, nothing is recorded. */
  originContextId?: string;
}

/** Minimum spec floor for a session prompt with no explicit title (#4925):
 * a prompt shorter than this cannot name any work, so accepting it would mint
 * a spec-less repo issue that costs a triage lane. 40 chars is the value the
 * stalled #4948 carried; an explicit title exempts the request (the caller
 * named the work). */
export const MIN_PROMPT_SPEC_CHARS = 40;

export function parseSessionRequest(body: unknown): SessionRequest {
  if (typeof body !== "object" || body === null) throw new ValidationError("body: must be a JSON object");
  const b = body as Record<string, unknown>;
  const req: SessionRequest = {
    repo: reqString(b, "repo"),
    prompt: reqString(b, "prompt"),
    title: optNonBlankString(b, "title"),
    model: parseModel(b.model),
    directory: optNonBlankString(b, "directory"),
    priority: resolvePriority(b.priority),
    issue: optBool(b, "issue", true),
    wait: optBool(b, "wait", true),
    originContextId: optNonBlankString(b, "origin_context_id"),
  };
  // Minimum-spec gate (#4925). It runs after every field validation above so
  // existing per-field errors keep precedence; an explicit title is the
  // caller naming the work, so it exempts the request.
  if (req.title === undefined && req.prompt.length < MIN_PROMPT_SPEC_CHARS) {
    throw new ValidationError(
      `prompt: too short to name any work (${req.prompt.length} < ${MIN_PROMPT_SPEC_CHARS} chars) and no title given — describe the work in the prompt or pass an explicit title`,
    );
  }
  return req;
}

/** Session-directory scoping for POST /v1/sessions (issues #2903, #2664).
 * One rule for every caller type (OIDC and bearer alike): a missing, empty,
 * or whitespace-only directory resolves to the target repo's clone, and an
 * explicit directory must be an absolute path equal to or inside that
 * clone AFTER symlink resolution (issue #3999). Relative paths, other
 * repos' clones, arbitrary absolute paths, and in-clone paths whose
 * resolved form escapes the clone (a committed symlink such as the
 * code clone's worktrees or nixpkgs links) are rejected BEFORE any
 * issue/task/session is created. Extra roots and allowlists stay out
 * of scope per design issue #2668. */
export function resolveSessionDirectory(
  callerType: "oidc" | "bearer",
  repo: string,
  directory: string | undefined,
  repoDirs: Record<string, string>,
): string {
  const scoped = repoDirs[repo];
  if (scoped === undefined) {
    throw new ValidationError(`directory: no repo directory is configured for ${repo}`);
  }
  const budget: SymlinkBudget = { expansions: 0 };
  const root = canonicalizeDirectory(scoped, budget);
  if (directory === undefined || directory.trim() === "") return root;
  const resolved = canonicalizeDirectory(directory, budget);
  if (resolved === root || resolved.startsWith(`${root}/`)) return resolved;
  throw new ValidationError(
    `directory: ${callerType} callers may only run inside the target repo clone (${root}) or a directory within it`,
  );
}

/** Canonicalize an absolute directory path: resolve each component's
 * symlinks as it is appended, so a ".." segment pops the RESOLVED parent
 * (kernel order), not the lexical one. A component that does not exist
 * cannot be a symlink, so the remaining tail is appended lexically onto
 * the canonical prefix (the nearest-existing-ancestor rule); a dangling
 * symlink still resolves through its readlink target, so a committed
 * link pointing outside the clone is judged by where it points, not by
 * whether its target happens to exist on this machine. Relative paths
 * are rejected. */
interface SymlinkBudget {
  expansions: number;
}

function canonicalizeDirectory(d: string, budget: SymlinkBudget, depth = 0): string {
  if (!d.startsWith("/")) {
    throw new ValidationError(`directory: must be an absolute path, got "${d}"`);
  }
  if (depth > 40) {
    throw new ValidationError(`directory: too many symlink levels in "${d}"`);
  }
  let resolved = "/";
  for (const seg of d.split("/")) {
    if (seg === "" || seg === ".") continue;
    if (seg === "..") {
      resolved = resolved.slice(0, resolved.lastIndexOf("/")) || "/";
      continue;
    }
    const next = resolved === "/" ? `/${seg}` : `${resolved}/${seg}`;
    resolved = resolveComponent(next, budget, depth);
  }
  return resolved;
}

function resolveComponent(path: string, budget: SymlinkBudget, depth: number): string {
  try {
    return realpathSync(path);
  } catch {
    // Nonexistent (or dangling): fall through to the symlink check.
  }
  try {
    if (lstatSync(path).isSymbolicLink()) {
      const target = readlinkSync(path);
      const parent = path.slice(0, path.lastIndexOf("/")) || "/";
      const absolute = target.startsWith("/") ? target : parent === "/" ? `/${target}` : `${parent}/${target}`;
      // The budget is shared across the WHOLE resolution, not per
      // recursion: a chain of dangling links shaped
      // lN -> l(N-1)/../l(N-1) doubles the expansions per level while
      // every individual recursion stays under the depth limit, so
      // only a global cap keeps total work linear (Codex review
      // round 2 of PR #4032). The kernel's per-syscall MAXSYMLINKS
      // bound inside realpathSync has the same shape.
      budget.expansions += 1;
      if (budget.expansions > 40) {
        throw new ValidationError(`directory: too many symlink expansions resolving "${path}"`);
      }
      return canonicalizeDirectory(absolute, budget, depth + 1);
    }
  } catch (e) {
    // Our own depth-limit error must terminate traversal, not be
    // swallowed as a filesystem miss: with a cyclic symlink
    // (loop -> loop/../loop) swallowing it lets the caller re-expand
    // the cycle segment by segment (Codex review of PR #4032).
    if (e instanceof ValidationError) throw e;
    // Not present at all: a plain lexical component.
  }
  return path;
}

export interface TaskRequest {
  repo: string;
  title: string;
  prompt: string;
  kind: TaskKind;
  priority: number;
  model: ModelRef | null;
  issue: boolean;
  issueNumber?: number;
  dedupeKey?: string;
  /** #3418: optional minimum uninterrupted budget in minutes. */
  requiredBudgetMinutes?: number;
}

/** Optional `required_budget_minutes` (#3418): when present it must
 * be a positive integer — the minimum uninterrupted budget the
 * enqueued task requires a claiming lane to declare. */
export function parseRequiredBudgetMinutes(input: unknown): number | undefined {
  if (input === undefined || input === null) return undefined;
  if (typeof input !== "number" || !Number.isInteger(input) || input < 1) {
    throw new ValidationError(`required_budget_minutes: must be a positive integer`);
  }
  return input;
}

/** Optional `issue_number`: when present it must be a positive integer —
 * the existing issue in `repo` the task attaches to instead of creating
 * a new one. */
export function parseIssueNumber(input: unknown): number | undefined {
  if (input === undefined || input === null) return undefined;
  if (typeof input !== "number" || !Number.isInteger(input) || input <= 0) {
    throw new ValidationError(`issue_number: must be a positive integer`);
  }
  return input;
}

export function parseTaskRequest(body: unknown): TaskRequest {
  if (typeof body !== "object" || body === null) throw new ValidationError("body: must be a JSON object");
  const b = body as Record<string, unknown>;
  const promptRaw = b.prompt ?? b.body;
  if (typeof promptRaw !== "string" || !promptRaw.trim()) {
    throw new ValidationError("prompt (or body): required non-empty string");
  }
  let kind: TaskKind = "triage";
  if (b.kind !== undefined && b.kind !== null) {
    if (typeof b.kind !== "string" || !(TASK_KINDS as readonly string[]).includes(b.kind)) {
      throw new ValidationError(`kind: must be one of ${TASK_KINDS.join("|")}`);
    }
    kind = b.kind as TaskKind;
  }
  return {
    repo: reqString(b, "repo"),
    title: reqString(b, "title"),
    prompt: promptRaw.trim(),
    kind,
    priority: resolvePriority(b.priority),
    model: parseModel(b.model),
    issue: optBool(b, "issue", false),
    issueNumber: parseIssueNumber(b.issue_number),
    dedupeKey: optNonBlankString(b, "dedupe_key"),
    requiredBudgetMinutes: parseRequiredBudgetMinutes(b.required_budget_minutes),
  };
}

interface AgentWakeRequest {
  agent: string;
  messageIds: number[];
  /** Optional originating-context identity (#16909 R2b): recorded
   * as the wake session's origination mapping when supplied. */
  originContextId?: string;
}

/** Parse the Message Bridge's generic webhook for one Fleet agent address. */
export function parseAgentWakeRequest(body: unknown): AgentWakeRequest {
  if (typeof body !== "object" || body === null || Array.isArray(body)) {
    throw new ValidationError("body: must be a JSON object");
  }
  const b = body as Record<string, unknown>;
  if (b.event !== "message.created") throw new ValidationError("event: must be message.created");
  const address = reqString(b, "address");
  const match = /^agent:([a-z0-9][a-z0-9._-]{0,63})$/.exec(address);
  if (!match) throw new ValidationError("address: must be agent:<name>");
  const rawIds = b.message_ids;
  if (!Array.isArray(rawIds) || rawIds.length === 0 || rawIds.length > 1000) {
    throw new ValidationError("message_ids: must be a non-empty list of up to 1000 positive integers");
  }
  const messageIds: number[] = [];
  for (const id of rawIds) {
    if (typeof id !== "number" || !Number.isSafeInteger(id) || id <= 0) {
      throw new ValidationError("message_ids: must be a non-empty list of up to 1000 positive integers");
    }
    messageIds.push(id);
  }
  return { agent: match[1]!, messageIds, originContextId: optNonBlankString(b, "origin_context_id") };
}

/** First line of a prompt, trimmed and length-capped — the fallback title. */
export function titleFromPrompt(prompt: string, max = 120): string {
  const first =
    prompt
      .split("\n")
      .map((l) => l.trim())
      .find((l) => l.length > 0) ?? "dispatch request";
  if (first.length <= max) return first;

  // Keep the UTF-16 cap and suffix, but don't leave half of a surrogate pair.
  let end = max - 1;
  if (end > 0 && end < first.length) {
    const before = first.charCodeAt(end - 1);
    const after = first.charCodeAt(end);
    if (before >= 0xd800 && before <= 0xdbff && after >= 0xdc00 && after <= 0xdfff) {
      end--;
    }
  }
  return first.slice(0, end) + "…";
}
