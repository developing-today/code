// PM-stack prompt submissions (#10032 S1, #10035 S6 chat/session surface, design #9539).
// A submission is a prompt typed into a prompt widget, stored as one record in
// a JSON file in the aggregator's data directory (PM_AGG_PROMPTS_FILE). Writes
// are atomic (temp file + rename), like the comments store. A stored
// submission is then handed to the fleet queue as a kind: prompt task when a
// queue is configured (prompt-queue.ts), and its queueItemId recorded here.
//
// S6 adds the chat/session surface on top of the same store: threads (replyTo),
// cross-references (refs), archive toggle, read/unread tracking for the
// notification count, and an opt-in push flag (notify).
//
// S3 (#10033) adds the sync modes on the same store: sync-block waits in-band
// for the answer via waitForAnswer (design §3.5/§3.7), and sync-ws streams the
// record over /ws/prompt/:id (see prompt-ws.ts).
//
// S5 (#10037) adds the specialized task variants: a submission may name a
// variant (reprioritize, detail-gather, compare-options, integrate-insights,
// report), whose template pre-fills the widget and whose default target and
// mode apply when the submission leaves them out (design §2, §3.2).
//
// S7 (#10036) adds attachments: a record carries the storage refs of the
// files uploaded with the submission (see prompt-attachments.ts). The
// blobs themselves live in the attachments directory, never in this file.
import { mkdir, readFile, rename, writeFile } from "node:fs/promises";
import { randomUUID } from "node:crypto";
import { dirname } from "node:path";
import { normalizeAttachments, type PromptAttachment } from "./prompt-attachments.ts";

export type { PromptAttachment } from "./prompt-attachments.ts";

export const PROMPT_SCOPES = ["section", "page", "stack", "agent"] as const;
// #10038 S2 (design §3.3) adds the pool tiers next to pool:auto.
export const PROMPT_TARGETS = [
  "claude",
  "muse",
  "pool:auto",
  "pool:low",
  "pool:medium",
  "pool:high",
  "decision",
] as const;
/** #10038 S2: the effort override; absent means the target picks (auto). */
export const PROMPT_EFFORTS = ["low", "medium", "high"] as const;
export const PROMPT_MODES = ["async", "sync-block", "sync-ws"] as const;
export const PROMPT_STATUSES = ["queued", "running", "answered", "failed"] as const;
export const PROMPT_DECISION_CONTEXT_LEVELS = ["low", "medium", "high"] as const;

export const PROMPT_VARIANTS = [
  "free",
  "reprioritize",
  "detail-gather",
  "compare-options",
  "integrate-insights",
  "report",
] as const;

export type PromptScope = (typeof PROMPT_SCOPES)[number];
export type PromptTarget = (typeof PROMPT_TARGETS)[number];
export type PromptMode = (typeof PROMPT_MODES)[number];
export type PromptEffort = (typeof PROMPT_EFFORTS)[number];
export type PromptStatus = (typeof PROMPT_STATUSES)[number];
export type PromptDecisionContextLevel = (typeof PROMPT_DECISION_CONTEXT_LEVELS)[number];
export type PromptVariant = (typeof PROMPT_VARIANTS)[number];
export type SpecializedPromptVariant = Exclude<PromptVariant, "free">;

/** #10037 S5 (design #9539 §2 "Specialized task variants"): what a variant
 *  pre-fills and which target and mode it defaults to. Every default can
 *  be overridden by the submission. "auto/workhorse" in the design is the
 *  pool:auto target. */
export interface PromptVariantSpec {
  label: string;
  template: string;
  target: PromptTarget;
  mode: PromptMode;
}

export const PROMPT_VARIANT_SPECS: Readonly<Record<SpecializedPromptVariant, PromptVariantSpec>> = {
  reprioritize: {
    label: "Reprioritize",
    template: "Reprioritize the following items: ",
    target: "pool:auto",
    mode: "async",
  },
  "detail-gather": {
    label: "Gather details",
    template: "Gather details on ",
    target: "muse",
    mode: "async",
  },
  "compare-options": {
    label: "Compare options",
    template: "Compare these options: ",
    target: "claude",
    mode: "sync-block",
  },
  "integrate-insights": {
    label: "Integrate insights",
    template: "Integrate new insights since last review: ",
    target: "claude",
    mode: "async",
  },
  report: {
    label: "Report",
    template: "Generate a report / refresh view of ",
    target: "pool:auto",
    mode: "async",
  },
};

export function isSpecializedVariant(v: unknown): v is SpecializedPromptVariant {
  return typeof v === "string" && v !== "free" && PROMPT_VARIANTS.includes(v as PromptVariant);
}

/** #10034 S4 (design #9539 §3.4): the `decision` variant's fields. The
 *  advanced constraints are conditional-clause objects, stored as given. */
export interface PromptDecisionSpec {
  contextLevel: PromptDecisionContextLevel;
  advancedConstraints: Record<string, unknown>[];
  contextGenerator: string | null;
}

export interface NewPrompt {
  scope: PromptScope;
  target: PromptTarget;
  mode: PromptMode;
  page: string;
  sectionRef: string | null;
  prompt: string;
  replyTo?: string | null;
  refs?: string[];
  notify?: boolean;
  /** S7: storage refs of files already persisted by the upload path
   *  (prompt-attachments.ts); the store only carries the refs. */
  attachments?: PromptAttachment[];
  /** #10034 S4: present when target is "decision". */
  decision?: PromptDecisionSpec;
  /** #10037 S5: the variant the submission came from; absent means free. */
  variant?: PromptVariant;
  /** #10038 S2: effort override; absent means auto. */
  effort?: PromptEffort;
}

export interface PromptRecord extends NewPrompt {
  id: string;
  threadId: string;
  status: PromptStatus;
  createdAt: string;
  answer?: string;
  error?: string;
  /** #10032 S1: the fleet queue task id once the submission is enqueued. */
  queueItemId?: string;
  archived: boolean;
  read: boolean;
  replyTo: string | null;
  refs: string[];
  notify: boolean;
  attachments: PromptAttachment[];
}

export interface PromptsFile {
  version: 1;
  prompts: PromptRecord[];
}

const MAX_PROMPT_CHARS = 8000;
const PAGE_ID = /^[a-z][a-z0-9-]{0,63}$/;

function normalizeRecord(raw: Partial<PromptRecord> & Record<string, unknown>): PromptRecord {
  const replyTo = typeof raw.replyTo === "string" ? raw.replyTo : null;
  const refs = Array.isArray(raw.refs) ? raw.refs.filter((x): x is string => typeof x === "string") : [];
  return {
    scope: (PROMPT_SCOPES.includes(raw.scope as PromptScope) ? raw.scope : "page") as PromptScope,
    target: (PROMPT_TARGETS.includes(raw.target as PromptTarget) ? raw.target : "claude") as PromptTarget,
    mode: (PROMPT_MODES.includes(raw.mode as PromptMode) ? raw.mode : "async") as PromptMode,
    page: typeof raw.page === "string" && PAGE_ID.test(raw.page) ? raw.page : "queue",
    sectionRef: typeof raw.sectionRef === "string" ? raw.sectionRef : null,
    prompt: typeof raw.prompt === "string" ? raw.prompt : "",
    replyTo,
    refs,
    notify: raw.notify === true,
    attachments: normalizeAttachments(raw.attachments),
    ...(raw.decision && typeof raw.decision === "object" ? { decision: raw.decision as PromptDecisionSpec } : {}),
    ...(PROMPT_VARIANTS.includes(raw.variant as PromptVariant) ? { variant: raw.variant as PromptVariant } : {}),
    ...(PROMPT_EFFORTS.includes(raw.effort as PromptEffort) ? { effort: raw.effort as PromptEffort } : {}),
    id: typeof raw.id === "string" ? raw.id : `prompt:${randomUUID()}`,
    threadId:
      typeof raw.threadId === "string" ? raw.threadId : typeof raw.id === "string" ? raw.id : `thread:${randomUUID()}`,
    status: (PROMPT_STATUSES.includes(raw.status as PromptStatus) ? raw.status : "queued") as PromptStatus,
    createdAt: typeof raw.createdAt === "string" ? raw.createdAt : new Date().toISOString(),
    answer: typeof raw.answer === "string" ? raw.answer : undefined,
    error: typeof raw.error === "string" ? raw.error : undefined,
    ...(typeof raw.queueItemId === "string" ? { queueItemId: raw.queueItemId } : {}),
    archived: raw.archived === true,
    read: raw.read === true,
  };
}

export function validateNewPrompt(body: unknown): { ok: true; value: NewPrompt } | { ok: false; error: string } {
  if (typeof body !== "object" || body === null || Array.isArray(body)) {
    return { ok: false, error: "body must be a JSON object" };
  }
  const b = { ...(body as Record<string, unknown>) };
  // #10037 S5: a specialized variant supplies the target and mode the
  // submission leaves out; an explicit target or mode always wins.
  if (b.variant !== undefined && !PROMPT_VARIANTS.includes(b.variant as PromptVariant)) {
    return { ok: false, error: `variant must be one of ${PROMPT_VARIANTS.join(", ")}` };
  }
  const variantSpec = isSpecializedVariant(b.variant) ? PROMPT_VARIANT_SPECS[b.variant] : null;
  if (variantSpec) {
    if (b.target === undefined || b.target === "") b.target = variantSpec.target;
    if (b.mode === undefined || b.mode === "") b.mode = variantSpec.mode;
  }
  if (!PROMPT_SCOPES.includes(b.scope as PromptScope))
    return { ok: false, error: "scope must be section, page, stack or agent" };
  if (!PROMPT_TARGETS.includes(b.target as PromptTarget))
    return { ok: false, error: `target must be one of ${PROMPT_TARGETS.join(", ")}` };
  // #10038 S2: an empty effort (the form's "auto" option) or null means auto.
  if (
    b.effort !== undefined &&
    b.effort !== null &&
    b.effort !== "" &&
    !PROMPT_EFFORTS.includes(b.effort as PromptEffort)
  )
    return { ok: false, error: "effort must be low, medium, high or left out for auto" };
  if (!PROMPT_MODES.includes(b.mode as PromptMode))
    return { ok: false, error: "mode must be async, sync-block or sync-ws" };
  if (typeof b.page !== "string" || !PAGE_ID.test(b.page)) return { ok: false, error: "page must be a page id" };
  if (b.sectionRef !== null && b.sectionRef !== undefined && typeof b.sectionRef !== "string") {
    return { ok: false, error: "sectionRef must be a string or null" };
  }
  if (b.scope === "section" && (typeof b.sectionRef !== "string" || b.sectionRef === "")) {
    return { ok: false, error: "section scope requires sectionRef" };
  }
  if (typeof b.prompt !== "string" || b.prompt.trim() === "")
    return { ok: false, error: "prompt must be non-empty text" };
  if (b.prompt.length > MAX_PROMPT_CHARS) return { ok: false, error: `prompt exceeds ${MAX_PROMPT_CHARS} characters` };
  if (variantSpec && b.prompt.trim() === variantSpec.template.trim()) {
    return { ok: false, error: `${String(b.variant)} prompt needs text after its template` };
  }

  // S6 optional fields
  let replyTo: string | null | undefined;
  if (b.replyTo !== undefined && b.replyTo !== null) {
    if (typeof b.replyTo !== "string" || b.replyTo.trim() === "") {
      return { ok: false, error: "replyTo must be a string or null" };
    }
    replyTo = b.replyTo;
  } else if (b.replyTo === null) {
    replyTo = null;
  }
  let refs: string[] | undefined;
  if (b.refs !== undefined) {
    if (!Array.isArray(b.refs) || !b.refs.every((x) => typeof x === "string")) {
      return { ok: false, error: "refs must be an array of strings" };
    }
    refs = b.refs as string[];
  }
  let notify: boolean | undefined;
  if (b.notify !== undefined) {
    if (typeof b.notify !== "boolean") return { ok: false, error: "notify must be a boolean" };
    notify = b.notify;
  }

  const value: NewPrompt = {
    scope: b.scope as PromptScope,
    target: b.target as PromptTarget,
    mode: b.mode as PromptMode,
    page: b.page as string,
    sectionRef: (b.sectionRef as string | null | undefined) ?? null,
    prompt: b.prompt as string,
  };
  if (replyTo !== undefined) value.replyTo = replyTo;
  if (refs !== undefined) value.refs = refs;
  if (notify !== undefined) value.notify = notify;
  if (b.variant !== undefined) value.variant = b.variant as PromptVariant;
  if (PROMPT_EFFORTS.includes(b.effort as PromptEffort)) value.effort = b.effort as PromptEffort;
  if (b.target === "decision") {
    const decision = validateDecisionSpec(b.decision);
    if (!decision.ok) return decision;
    value.decision = decision.value;
  }
  return { ok: true, value };
}

function validateDecisionSpec(raw: unknown): { ok: true; value: PromptDecisionSpec } | { ok: false; error: string } {
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) {
    return { ok: false, error: "decision must be an object when target is decision" };
  }
  const d = raw as Record<string, unknown>;
  if (!PROMPT_DECISION_CONTEXT_LEVELS.includes(d.contextLevel as PromptDecisionContextLevel))
    return { ok: false, error: "decision.contextLevel must be low, medium or high" };
  if (
    !Array.isArray(d.advancedConstraints) ||
    !d.advancedConstraints.every((c) => typeof c === "object" && c !== null && !Array.isArray(c))
  ) {
    return { ok: false, error: "decision.advancedConstraints must be an array of objects" };
  }
  if (
    d.contextGenerator !== null &&
    (typeof d.contextGenerator !== "string" || !/^(model|task):.+$/.test(d.contextGenerator))
  ) {
    return { ok: false, error: "decision.contextGenerator must be null, model:<id> or task:<queue-id>" };
  }
  return {
    ok: true,
    value: {
      contextLevel: d.contextLevel as PromptDecisionContextLevel,
      advancedConstraints: d.advancedConstraints as Record<string, unknown>[],
      contextGenerator: d.contextGenerator as string | null,
    },
  };
}

export class PromptsStore {
  private prompts: PromptRecord[] = [];
  private loadPromise: Promise<void> | null = null;
  private writeChain: Promise<void> = Promise.resolve();
  private writeSeq = 0;

  constructor(private readonly path: string) {}

  async load(): Promise<void> {
    if (!this.loadPromise) this.loadPromise = this.doLoad();
    return this.loadPromise;
  }

  private async doLoad(): Promise<void> {
    try {
      const parsed = JSON.parse(await readFile(this.path, "utf8")) as PromptsFile | { prompts?: unknown[] };
      const raw = Array.isArray((parsed as { prompts?: unknown[] }).prompts)
        ? (parsed as { prompts: unknown[] }).prompts
        : [];
      this.prompts = raw.map((r) => normalizeRecord((r ?? {}) as Partial<PromptRecord> & Record<string, unknown>));
    } catch (err) {
      if ((err as NodeJS.ErrnoException).code !== "ENOENT") throw err;
    }
  }

  async add(input: NewPrompt, now = new Date()): Promise<PromptRecord> {
    await this.load();
    const replyTo = input.replyTo ?? null;
    // Resolve thread: inherit from referenced prompt if present.
    let threadId: string;
    if (replyTo) {
      const parent = this.prompts.find((p) => p.id === replyTo);
      threadId = parent ? parent.threadId : `thread:${randomUUID()}`;
    } else {
      threadId = `thread:${randomUUID()}`;
    }
    const record: PromptRecord = {
      scope: input.scope,
      target: input.target,
      mode: input.mode,
      page: input.page,
      sectionRef: input.sectionRef,
      prompt: input.prompt,
      replyTo,
      refs: input.refs ?? [],
      notify: input.notify ?? false,
      attachments: normalizeAttachments(input.attachments),
      ...(input.decision ? { decision: input.decision } : {}),
      ...(input.variant ? { variant: input.variant } : {}),
      ...(input.effort ? { effort: input.effort } : {}),
      id: `prompt:${randomUUID()}`,
      threadId,
      status: "queued",
      createdAt: now.toISOString(),
      archived: false,
      read: false,
    };
    // top-level thread id = its own id? Use record.id for root to be intuitive.
    if (!replyTo) record.threadId = record.id;
    await this.enqueue(async () => {
      this.prompts.unshift(record);
      try {
        await this.write();
      } catch (err) {
        this.prompts = this.prompts.filter((p) => p.id !== record.id);
        throw err;
      }
    });
    return record;
  }

  async get(id: string): Promise<PromptRecord | null> {
    await this.load();
    return this.prompts.find((p) => p.id === id) ?? null;
  }

  async list(
    filter: {
      page?: string;
      status?: PromptStatus;
      archived?: boolean;
      threadId?: string;
      replyTo?: string;
      includeArchived?: boolean;
    } = {},
  ): Promise<PromptRecord[]> {
    await this.load();
    return this.prompts.filter((p) => {
      if (filter.page !== undefined && p.page !== filter.page) return false;
      if (filter.status !== undefined && p.status !== filter.status) return false;
      if (filter.threadId !== undefined && p.threadId !== filter.threadId) return false;
      if (filter.replyTo !== undefined && p.replyTo !== filter.replyTo) return false;
      const showArchived = filter.archived === true || filter.includeArchived === true;
      if (!showArchived && p.archived) return false;
      if (filter.archived === false && p.archived) return false;
      if (filter.archived === true && !p.archived) return false;
      return true;
    });
  }

  async thread(threadId: string): Promise<PromptRecord[]> {
    await this.load();
    return this.prompts
      .filter((p) => p.threadId === threadId)
      .slice()
      .sort((a, b) => (a.createdAt < b.createdAt ? -1 : a.createdAt > b.createdAt ? 1 : 0));
  }

  async threads(): Promise<{ threadId: string; prompts: PromptRecord[] }[]> {
    await this.load();
    const map = new Map<string, PromptRecord[]>();
    for (const p of this.prompts) {
      if (p.archived) continue;
      const arr = map.get(p.threadId) ?? [];
      arr.push(p);
      map.set(p.threadId, arr);
    }
    return [...map.entries()].map(([threadId, prompts]) => ({
      threadId,
      prompts: prompts.slice().sort((a, b) => (a.createdAt < b.createdAt ? -1 : 1)),
    }));
  }

  async update(
    id: string,
    patch: {
      status?: PromptStatus;
      answer?: string;
      error?: string;
      archived?: boolean;
      read?: boolean;
      refs?: string[];
      replyTo?: string | null;
      queueItemId?: string;
    } = {},
  ): Promise<PromptRecord | null> {
    await this.load();
    const idx = this.prompts.findIndex((p) => p.id === id);
    if (idx === -1) return null;
    const rec = this.prompts[idx];
    if (patch.status !== undefined && PROMPT_STATUSES.includes(patch.status)) rec.status = patch.status;
    if (patch.answer !== undefined) rec.answer = patch.answer;
    if (patch.error !== undefined) rec.error = patch.error;
    if (typeof patch.queueItemId === "string") rec.queueItemId = patch.queueItemId;
    if (patch.archived !== undefined) rec.archived = patch.archived === true;
    if (patch.read !== undefined) rec.read = patch.read === true;
    if (patch.refs !== undefined && Array.isArray(patch.refs))
      rec.refs = patch.refs.filter((x) => typeof x === "string");
    if (patch.replyTo !== undefined) {
      rec.replyTo = typeof patch.replyTo === "string" ? patch.replyTo : null;
    }
    await this.enqueue(async () => {
      await this.write();
    });
    return rec;
  }

  async markArchived(id: string, archived: boolean): Promise<PromptRecord | null> {
    return this.update(id, { archived });
  }

  async markRead(id: string, read = true): Promise<PromptRecord | null> {
    return this.update(id, { read });
  }

  async unreadCount(): Promise<number> {
    await this.load();
    return this.prompts.filter((p) => !p.read && !p.archived).length;
  }

  async count(filter: { status?: PromptStatus; archived?: boolean; read?: boolean } = {}): Promise<number> {
    await this.load();
    return this.prompts.filter((p) => {
      if (filter.status !== undefined && p.status !== filter.status) return false;
      if (filter.archived !== undefined && p.archived !== filter.archived) return false;
      if (filter.read !== undefined && p.read !== filter.read) return false;
      return true;
    }).length;
  }

  /**
   * S3 sync-block support (#10033, design §3.5): wait until the record
   * reaches a terminal status (answered/failed) or the timeout elapses.
   * The store is the single in-process writer — answers land through
   * this instance's update() via PATCH /api/prompt/:id — so polling the
   * in-memory copy is exact, never a stale read. The outcome is typed so
   * the route can answer with the design's response shapes.
   */
  async waitForAnswer(id: string, opts: { timeoutMs: number; pollMs?: number }): Promise<PromptWaitResult> {
    const pollMs = Math.max(1, opts.pollMs ?? 25);
    const deadline = Date.now() + Math.max(0, opts.timeoutMs);
    for (;;) {
      const record = await this.get(id);
      if (!record) return { outcome: "not-found" };
      if (record.status === "answered") return { outcome: "answered", record };
      if (record.status === "failed") return { outcome: "failed", record };
      const remaining = deadline - Date.now();
      if (remaining <= 0) return { outcome: "timeout", record };
      await new Promise((resolve) => setTimeout(resolve, Math.min(pollMs, remaining)));
    }
  }

  // Writes are serialized and each one uses a unique temp path (#12222):
  // concurrent adds shared one pid-only temp path, so most renames failed
  // with ENOENT while their records stayed in memory. A failed add is
  // rolled back inside its own serialized slot, so it rejects only its
  // caller and never reaches a later write.
  private enqueue(job: () => Promise<void>): Promise<void> {
    const run = this.writeChain.then(job);
    this.writeChain = run.catch(() => {});
    return run;
  }

  private async write(): Promise<void> {
    const file: PromptsFile = { version: 1, prompts: this.prompts };
    await mkdir(dirname(this.path), { recursive: true });
    const tmp = `${this.path}.tmp-${process.pid}-${++this.writeSeq}`;
    await writeFile(tmp, JSON.stringify(file, null, 2));
    await rename(tmp, this.path);
  }
}

/** The typed outcome of a sync-block wait (#10033 S3). */
export type PromptWaitResult =
  | { outcome: "answered"; record: PromptRecord }
  | { outcome: "failed"; record: PromptRecord }
  | { outcome: "timeout"; record: PromptRecord }
  | { outcome: "not-found" };

/** Design §3.7: the sync-block response body for an answered prompt.
 *  The attachments are the submission's S7 storage refs, echoed so a
 *  sync caller sees the full record shape (§3.2) in the answer body. */
export function promptAnswerBody(record: PromptRecord): {
  id: string;
  status: PromptStatus;
  answer: string;
  attachments: PromptAttachment[];
} {
  return { id: record.id, status: record.status, answer: record.answer ?? "", attachments: record.attachments };
}

/**
 * Maps a sync-block wait outcome to the route's HTTP status + body.
 * Answered and failed are in-band results (200, the design §3.7/§3.8
 * shapes); a timeout is a typed 504 result naming the configured wait,
 * so a caller can tell "no answer yet" apart from a prompt failure.
 */
export function syncBlockHttpResult(
  wait: PromptWaitResult,
  timeoutMs: number,
): { status: number; body: Record<string, unknown> } {
  switch (wait.outcome) {
    case "answered":
      return { status: 200, body: { ...promptAnswerBody(wait.record) } };
    case "failed":
      return {
        status: 200,
        body: { id: wait.record.id, status: "failed", error: wait.record.error ?? "prompt failed" },
      };
    case "timeout":
      return {
        status: 504,
        body: {
          id: wait.record.id,
          status: "timeout",
          error: `prompt not answered within ${timeoutMs} ms`,
          timeoutMs,
        },
      };
    case "not-found":
      return { status: 404, body: { error: "prompt not found" } };
  }
}

/** The /ws/prompt/:id channel message for a record (design §3.8 shape). */
export function promptChannelMessage(record: PromptRecord): Record<string, unknown> {
  const msg: Record<string, unknown> = { id: record.id, status: record.status };
  if (record.answer !== undefined) msg.answer = record.answer;
  if (record.error !== undefined) msg.error = record.error;
  return msg;
}
