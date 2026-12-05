// What the owner chooses when he sends something to be done.
//
// Left alone, it goes in at the top of the queue: now, and critical.
// He can say how soon and how much it matters (the two together are the
// queue's one claim number), the day it is wanted by, what it waits for,
// a note for whoever takes it, and names and values of his own.
//
// Filing the task itself is not here: Cloudflare files it through the
// queue's own enqueue verb (edge/src/direct.ts, queueEnqueue) and a
// machine through the fleet binary. What is here is the choices, how
// they are checked and said, and the one thing the queue has no verb
// for at filing: a task that waits for others from the start. The
// queue blocks a task on others only for the lane that holds it
// (`block`); filed waiting, the row is what that verb leaves (status
// blocked, the dependencies on the row, a `blocked` event), so the
// queue's own recheck frees it when they clear, or when the longest it
// may wait runs out. test/filing.test.ts holds that row to the one the
// verb itself leaves.
import { OpError } from "./errors.ts";

/** The console's owner-facing urgency/importance choices as queue priority
 * values; lower is claimed sooner. The queue validator accepts integer
 * priorities in its numeric range rather than a closed set of bands. */
export const SCALE = [10, 20, 30, 40, 50, 70, 90] as const;
/** Who the queue's events name for what this app does. */
export const FILER = "pm-console";
/** A blocker is looked at again this often, and waited for at most this
 * long (the block verb's default and its ceiling). */
export const RECHECK_SECONDS = 900;
export const WAIT_SECONDS = 604800;

// ---- urgency, importance and the claim order ---------------------------

/** How soon it should be picked up. */
export const URGENCIES = [
  ["now", "Now", "picked up next"],
  ["today", "Today", "picked up today"],
  ["week", "This week", "picked up this week"],
  ["later", "Whenever", "picked up when there is room"],
] as const;
/** How much it matters. */
export const IMPORTANCES = [
  ["critical", "Critical"],
  ["high", "High"],
  ["normal", "Normal"],
  ["low", "Low"],
] as const;
export type Urgency = (typeof URGENCIES)[number][0];
export type Importance = (typeof IMPORTANCES)[number][0];

/** The queue has one number, its claim order. Urgency and importance
 * each move it a step down the scale: now and critical is the top
 * (10), whenever and low the bottom (90), and each of the seven steps
 * between is one of the scale's seven numbers. */
export function claimPriority(urgency: Urgency, importance: Importance): number {
  const u = URGENCIES.findIndex((x) => x[0] === urgency);
  const i = IMPORTANCES.findIndex((x) => x[0] === importance);
  return SCALE[Math.max(0, u) + Math.max(0, i)];
}

/** The queue's word for a priority (category_for_priority), which is
 * also the issue label the queue gives it (`priority/<category>`). */
export function category(priority: number): "critical" | "high" | "normal" | "low" {
  if (priority <= 10) return "critical";
  if (priority <= 30) return "high";
  if (priority <= 50) return "normal";
  return "low";
}

/** The label a prompt's issue gets for where its task goes in. The top
 * of the queue is `expedite`, as every prompt was before there was a
 * choice. Anything else gets the queue's own label for its priority,
 * and not `expedite`: the queue moves a task whose issue carries that
 * label to the expedite band, whatever was chosen. */
export function rankLabel(priority: number): string {
  return priority <= SCALE[0] ? "expedite" : `priority/${category(priority)}`;
}

// ---- what the owner says about a task ----------------------------------

/** Something a task waits for, as the queue keeps it (the block verb's
 * dependencies). */
export type Blocker = { kind: "issue" | "pr"; repo: string; number: number } | { kind: "task"; task_id: number };

export interface FilingOptions {
  urgency: Urgency;
  importance: Importance;
  /** The day it is wanted by (UTC), or null. */
  due: string | null;
  blockers: Blocker[];
  /** Words for whoever picks it up. */
  note: string;
  /** Anything else, as names and values. */
  metadata: Record<string, string>;
}

export const DEFAULT_OPTIONS: Readonly<FilingOptions> = Object.freeze({
  urgency: "now",
  importance: "critical",
  due: null,
  blockers: [],
  note: "",
  metadata: {},
});

const REPO = /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/;
const NOTE_MAX = 2000;
const META_KEYS = 12;
const META_KEY = /^[A-Za-z0-9_.-]{1,40}$/;
const META_VALUE_MAX = 200;
const BLOCKERS_MAX = 8;
/** The note and the names together, as bytes on the task: the queue
 * refuses a task whose payload is over its ceiling (16 KB), and the
 * rest of a prompt's task is about 2 KB. */
const WORDS_MAX_BYTES = 6000;

/** A blocker as the owner writes it: `#123`, `owner/repo#123`, `PR #45`,
 * `task 6789`, or an issue's or pull request's address. A bare number
 * with # is an issue of this repository. */
export function parseBlocker(text: string, repo: string): Blocker | null {
  const s = text.trim();
  const task = /^task\s*#?\s*([1-9]\d{0,8})$/i.exec(s);
  if (task) return { kind: "task", task_id: Number(task[1]) };
  const link =
    /^https:\/\/github\.com\/([A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+)\/(issues|pull)\/([1-9]\d{0,8})\/?(?:[?#].*)?$/.exec(s);
  if (link) return { kind: link[2] === "pull" ? "pr" : "issue", repo: link[1], number: Number(link[3]) };
  const short = /^(?:(pr|pull request)\s*)?(?:([A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+))?#([1-9]\d{0,8})$/i.exec(s);
  if (short) return { kind: short[1] ? "pr" : "issue", repo: short[2] ?? repo, number: Number(short[3]) };
  return null;
}

/** How a blocker is said. */
export function blockerSaid(b: Blocker, repo: string): string {
  if (b.kind === "task") return `task ${b.task_id}`;
  const where = b.repo === repo ? "" : b.repo;
  return b.kind === "pr" ? `pull request ${where}#${b.number}` : `${where}#${b.number}`;
}

const isDay = (s: string) =>
  /^\d{4}-\d{2}-\d{2}$/.test(s) && new Date(`${s}T00:00:00Z`).toISOString().slice(0, 10) === s;

/** The owner's choices from an action's arguments: anything left out is
 * the default (now, critical, nothing else); anything given that is not
 * one of them is refused, and says why. */
export function filingOptions(args: Record<string, unknown>, repo: string): FilingOptions {
  const out: FilingOptions = { ...DEFAULT_OPTIONS, blockers: [], metadata: {} };
  if (args.urgency !== undefined) {
    if (!URGENCIES.some((u) => u[0] === args.urgency)) {
      throw new OpError(400, `urgency: one of ${URGENCIES.map((u) => u[0]).join(", ")}`);
    }
    out.urgency = args.urgency as Urgency;
  }
  if (args.importance !== undefined) {
    if (!IMPORTANCES.some((u) => u[0] === args.importance)) {
      throw new OpError(400, `importance: one of ${IMPORTANCES.map((u) => u[0]).join(", ")}`);
    }
    out.importance = args.importance as Importance;
  }
  if (args.due !== undefined && args.due !== null && args.due !== "") {
    if (typeof args.due !== "string" || !isDay(args.due)) throw new OpError(400, "due: a day, as YYYY-MM-DD");
    out.due = args.due;
  }
  if (args.blockers !== undefined) {
    if (!Array.isArray(args.blockers)) throw new OpError(400, "blockers: a list");
    if (args.blockers.length > BLOCKERS_MAX) throw new OpError(400, `blockers: at most ${BLOCKERS_MAX}`);
    for (const raw of args.blockers) {
      const b = typeof raw === "string" ? parseBlocker(raw, repo) : null;
      if (!b) {
        throw new OpError(
          400,
          `blockers: "${String(raw).slice(0, 60)}" is not an issue, pull request or task (#123, PR #45, task 6789)`,
        );
      }
      if (b.kind !== "task" && !REPO.test(b.repo)) throw new OpError(400, `blockers: ${b.repo} is not owner/name`);
      const said = JSON.stringify(b);
      if (!out.blockers.some((x) => JSON.stringify(x) === said)) out.blockers.push(b);
    }
  }
  if (args.note !== undefined && args.note !== null) {
    if (typeof args.note !== "string" || args.note.length > NOTE_MAX) {
      throw new OpError(400, `note: at most ${NOTE_MAX} characters`);
    }
    out.note = args.note.trim();
  }
  if (args.metadata !== undefined && args.metadata !== null) {
    const m = args.metadata;
    if (typeof m !== "object" || Array.isArray(m)) throw new OpError(400, "metadata: names and values");
    const entries = Object.entries(m as Record<string, unknown>);
    if (entries.length > META_KEYS) throw new OpError(400, `metadata: at most ${META_KEYS} names`);
    for (const [k, v] of entries) {
      if (!META_KEY.test(k))
        throw new OpError(400, `metadata: "${k.slice(0, 50)}" is not a name (letters, digits, . _ -, up to 40)`);
      if (typeof v !== "string" || v.length > META_VALUE_MAX) {
        throw new OpError(400, `metadata: ${k} must be words of at most ${META_VALUE_MAX} characters`);
      }
      out.metadata[k] = v;
    }
  }
  const bytes = new TextEncoder().encode(JSON.stringify({ note: out.note, metadata: out.metadata })).length;
  if (bytes > WORDS_MAX_BYTES) {
    throw new OpError(400, `note and metadata: together at most ${WORDS_MAX_BYTES} bytes`);
  }
  return out;
}

/** Whether the choices are as he found them: a plain send. */
export function isPlain(o: FilingOptions): boolean {
  return Object.keys(optionArgs(o, "")).length === 0;
}

/** The choices that are not the defaults, as an action's arguments:
 * what the app sends, and what a machine is handed. */
export function optionArgs(o: FilingOptions, repo: string): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  if (o.urgency !== DEFAULT_OPTIONS.urgency) out.urgency = o.urgency;
  if (o.importance !== DEFAULT_OPTIONS.importance) out.importance = o.importance;
  if (o.due) out.due = o.due;
  if (o.blockers.length) out.blockers = o.blockers.map((b) => blockerArg(b, repo));
  if (o.note) out.note = o.note;
  if (Object.keys(o.metadata).length) out.metadata = o.metadata;
  return out;
}

/** A blocker as written in an action's arguments (read back by parseBlocker). */
function blockerArg(b: Blocker, repo: string): string {
  if (b.kind === "task") return `task ${b.task_id}`;
  return `${b.kind === "pr" ? "PR " : ""}${b.repo === repo ? "" : b.repo}#${b.number}`;
}

/** What he chose, for the task's payload, so whoever takes the task
 * sees it without the issue. */
export function ownerBlock(o: FilingOptions, priority: number) {
  return {
    urgency: o.urgency,
    importance: o.importance,
    priority,
    ...(o.due ? { due: o.due } : {}),
    ...(o.blockers.length ? { blockers: o.blockers } : {}),
    ...(o.note ? { note: o.note } : {}),
    ...(Object.keys(o.metadata).length ? { metadata: o.metadata } : {}),
  };
}

/** What he chose, as lines for the issue: only what is not the default,
 * so a plain "do this" reads as before. */
export function ownerLines(o: FilingOptions, repo: string): string[] {
  const lines: string[] = [];
  const u = URGENCIES.find((x) => x[0] === o.urgency);
  const i = IMPORTANCES.find((x) => x[0] === o.importance);
  const p = claimPriority(o.urgency, o.importance);
  if (o.urgency !== "now" || o.importance !== "critical") {
    lines.push(`**Urgency:** ${u?.[1]} · **Importance:** ${i?.[1]} · queue priority ${p}`);
  }
  if (o.due) lines.push(`**Wanted by:** ${o.due}`);
  if (o.blockers.length) lines.push(`**Waits for:** ${o.blockers.map((b) => blockerSaid(b, repo)).join(", ")}`);
  if (o.note) lines.push(`**Note:** ${o.note}`);
  const meta = Object.entries(o.metadata);
  if (meta.length) lines.push(`**Metadata:** ${meta.map(([k, v]) => `${k}=${v}`).join("; ")}`);
  return lines;
}

// ---- a task that waits from the start -----------------------------------

/** A time as the queue writes it: to the second, Z. */
export const queueTime = (d: Date) => d.toISOString().replace(/\.\d{3}Z$/, "Z");

/** What a task filed waiting carries, over the row the enqueue verb
 * makes: what the block verb leaves on a task blocked on these, and the
 * event it writes. `blocked_via` says the owner did it, where the verb
 * says a lane did. */
export function waiting(blockers: Blocker[], repo: string, now: Date) {
  const at = queueTime(now);
  const until = queueTime(new Date(now.getTime() + WAIT_SECONDS * 1000));
  const blocker = `waits for ${blockers.map((b) => blockerSaid(b, repo)).join(", ")}`;
  const deps = blockers.map((b) => ({
    kind: b.kind,
    state: "open",
    reason: "the owner said to wait for it",
    recorded_by: FILER,
    recorded_at: at,
    last_checked_at: null,
    last_observed: null,
    ...(b.kind === "task" ? { task_id: b.task_id } : { repo: b.repo, number: b.number }),
  }));
  const mark = { blocker, reason_class: "dependency", blocked_via: "owner" };
  return {
    /** Laid over the row's columns. */
    row: {
      status: "blocked",
      blocked_deps: deps,
      dep_next_recheck_at: at,
      dep_blocked_until: until,
      dep_recheck_seconds: RECHECK_SECONDS,
    },
    /** Merged into the row's progress and its result. */
    mark,
    /** The `blocked` event's detail. */
    event: {
      blocker,
      reason_class: "dependency",
      deps,
      dep_blocked_until: until,
      dep_recheck_seconds: RECHECK_SECONDS,
    },
    at,
  };
}
