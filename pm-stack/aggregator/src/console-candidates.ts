// Console producer intake (#14084 S3): the console Notifier detects
// trouble (a unit failed, a store token running out, a Worker that
// stopped answering) and submits it here as ConsoleNotificationCandidate
// rows instead of pushing it from its own sender. Accepted candidates are
// kept by objectRef and ride every dashboard snapshot while they stand,
// so the unified pipeline's per-endpoint preferences, history/dedupe,
// quiet-hours digest and sender treat them like any derived candidate.
//
// Identity: objectRef names the thing in trouble and stateFingerprint
// names its state. A resubmission of the same pair (a console retry
// after a lost answer) replaces the row with no new state, so the
// pipeline's dedupe holds it to one send. A new state for the same
// objectRef replaces the old row, ending its episode. `cleared` drops a
// row when the console sees the thing well again. A row the console
// never clears ages out after CONSOLE_CANDIDATE_RETENTION_MS.
import { mkdir, readFile, rename, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import type { ConsoleNotificationCandidate } from "./notifications.ts";

export const CONSOLE_CANDIDATE_RETENTION_MS = 7 * 24 * 60 * 60_000;
export const CONSOLE_CANDIDATE_MAX_BATCH = 50;
export const CONSOLE_CANDIDATE_MAX_ACTIVE = 200;
export const CONSOLE_TROUBLE_REF_PREFIX = "console:trouble:";

export interface ConsoleCandidateBatch {
  candidates: ConsoleNotificationCandidate[];
  cleared: string[];
}

interface StoredCandidate {
  candidate: ConsoleNotificationCandidate;
  acceptedAt: string;
}

const isText = (v: unknown, max: number): v is string => typeof v === "string" && v.length > 0 && v.length <= max;
const isRef = (v: unknown): v is string =>
  isText(v, 200) && v.startsWith(CONSOLE_TROUBLE_REF_PREFIX) && v.length > CONSOLE_TROUBLE_REF_PREFIX.length;

/** Strict shape check for the intake body. Only the trouble class is
 * accepted in this slice; landing URLs must be same-origin paths. */
export function validateConsoleCandidateBatch(
  body: unknown,
): { ok: true; value: ConsoleCandidateBatch } | { ok: false; error: string } {
  if (!body || typeof body !== "object" || Array.isArray(body)) return { ok: false, error: "body must be an object" };
  const raw = body as Record<string, unknown>;
  for (const key of Object.keys(raw)) {
    if (key !== "candidates" && key !== "cleared") return { ok: false, error: `unknown field ${key}` };
  }
  const list = raw.candidates ?? [];
  const cleared = raw.cleared ?? [];
  if (!Array.isArray(list)) return { ok: false, error: "candidates must be an array" };
  if (!Array.isArray(cleared)) return { ok: false, error: "cleared must be an array" };
  if (list.length > CONSOLE_CANDIDATE_MAX_BATCH || cleared.length > CONSOLE_CANDIDATE_MAX_ACTIVE) {
    return { ok: false, error: "batch too large" };
  }
  if (list.length === 0 && cleared.length === 0) return { ok: false, error: "empty batch" };
  const candidates: ConsoleNotificationCandidate[] = [];
  const seen = new Set<string>();
  for (const [i, item] of list.entries()) {
    if (!item || typeof item !== "object" || Array.isArray(item)) {
      return { ok: false, error: `candidates[${i}] must be an object` };
    }
    const c = item as Record<string, unknown>;
    if (c.class !== "trouble") return { ok: false, error: `candidates[${i}].class must be trouble` };
    if (!isRef(c.objectRef))
      return { ok: false, error: `candidates[${i}].objectRef must start with ${CONSOLE_TROUBLE_REF_PREFIX}` };
    if (seen.has(c.objectRef)) return { ok: false, error: `candidates[${i}].objectRef repeats in the batch` };
    seen.add(c.objectRef);
    if (!isText(c.stateFingerprint, 200)) return { ok: false, error: `candidates[${i}].stateFingerprint invalid` };
    if (!isText(c.title, 200)) return { ok: false, error: `candidates[${i}].title invalid` };
    if (!isText(c.body, 1000)) return { ok: false, error: `candidates[${i}].body invalid` };
    if (!isText(c.url, 500) || !c.url.startsWith("/") || c.url.startsWith("//")) {
      return { ok: false, error: `candidates[${i}].url must be a same-origin path` };
    }
    if (!isText(c.observedAt, 40) || Number.isNaN(Date.parse(c.observedAt))) {
      return { ok: false, error: `candidates[${i}].observedAt must be a timestamp` };
    }
    if (typeof c.breakthrough !== "boolean")
      return { ok: false, error: `candidates[${i}].breakthrough must be boolean` };
    candidates.push({
      class: "trouble",
      objectRef: c.objectRef,
      stateFingerprint: c.stateFingerprint,
      title: c.title,
      body: c.body,
      url: c.url,
      observedAt: new Date(Date.parse(c.observedAt)).toISOString(),
      breakthrough: c.breakthrough,
    });
  }
  for (const [i, ref] of cleared.entries()) {
    if (!isRef(ref)) return { ok: false, error: `cleared[${i}] must start with ${CONSOLE_TROUBLE_REF_PREFIX}` };
    if (seen.has(ref)) return { ok: false, error: `cleared[${i}] is also submitted in this batch` };
  }
  return { ok: true, value: { candidates, cleared: cleared as string[] } };
}

/** File-backed store of the console candidates that currently stand.
 * Writes are serialised in-process and land by rename. */
export class ConsoleCandidateStore {
  private chain: Promise<unknown> = Promise.resolve();

  constructor(private readonly file: string) {}

  private async load(): Promise<Record<string, StoredCandidate>> {
    try {
      const parsed = JSON.parse(await readFile(this.file, "utf8")) as unknown;
      return parsed && typeof parsed === "object" && !Array.isArray(parsed)
        ? (parsed as Record<string, StoredCandidate>)
        : {};
    } catch {
      return {};
    }
  }

  private static live(rows: Record<string, StoredCandidate>, now: number): Record<string, StoredCandidate> {
    const out: Record<string, StoredCandidate> = {};
    for (const [ref, row] of Object.entries(rows)) {
      const at = Date.parse(row?.acceptedAt ?? "");
      if (row?.candidate && Number.isFinite(at) && now - at < CONSOLE_CANDIDATE_RETENTION_MS) out[ref] = row;
    }
    return out;
  }

  /** Apply one accepted batch; resolves once it is on disk. */
  apply(batch: ConsoleCandidateBatch, now: number = Date.now()): Promise<{ active: number }> {
    const run = this.chain.then(async () => {
      const rows = ConsoleCandidateStore.live(await this.load(), now);
      for (const ref of batch.cleared) delete rows[ref];
      for (const candidate of batch.candidates) {
        rows[candidate.objectRef] = { candidate, acceptedAt: new Date(now).toISOString() };
      }
      if (Object.keys(rows).length > CONSOLE_CANDIDATE_MAX_ACTIVE)
        throw new Error("too many active console candidates");
      await mkdir(dirname(this.file), { recursive: true, mode: 0o700 });
      const tmp = `${this.file}.tmp`;
      await writeFile(tmp, `${JSON.stringify(rows)}\n`, { mode: 0o600 });
      await rename(tmp, this.file);
      return { active: Object.keys(rows).length };
    });
    this.chain = run.catch(() => undefined);
    return run;
  }

  /** The candidates that stand at `now`, for the dashboard snapshot. */
  async current(now: number = Date.now()): Promise<ConsoleNotificationCandidate[]> {
    await this.chain;
    return Object.values(ConsoleCandidateStore.live(await this.load(), now)).map((row) => row.candidate);
  }
}

/** Where the store lives: beside the notification history. */
export function consoleCandidatesFile(notificationsFile: string): string {
  return join(dirname(notificationsFile), "console-candidates.json");
}

let shared: ConsoleCandidateStore | null = null;
let sharedFile: string | null = null;
export function consoleCandidateStore(notificationsFile: string): ConsoleCandidateStore {
  const file = consoleCandidatesFile(notificationsFile);
  if (!shared || sharedFile !== file) {
    shared = new ConsoleCandidateStore(file);
    sharedFile = file;
  }
  return shared;
}
