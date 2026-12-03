// Prompt submissions onto the fleet queue (#10032 S1, design #9539 §3.5/§5).
// A submission is stored first (prompts.ts), then handed to the fleet queue
// as one repo-task/v1 packet of kind "prompt". The packet's identity is the
// prompt-store submission ID (#16005): payload.prompt.id = "prompt:<UUIDv4>"
// and the dedupe key is repo-health:v1:prompt:<repo>:submission:<UUIDv4>, so
// resubmitting the same record never makes a second queue item. A worker
// claims it, runs the prompt against the target named in the payload, and
// writes the answer back with PATCH /api/prompt/:id.
//
// Enqueueing is opt-in: with no queue configured (PM_AGG_PROMPT_QUEUE unset)
// a submission is only stored, as before this slice.
import { execFile } from "node:child_process";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { PromptRecord, PromptsStore } from "./prompts.ts";

export const PROMPT_TASK_REPO = "developing-today/code";
/** Design §5: a prompt queue item defaults to medium-high priority. */
export const PROMPT_TASK_PRIORITY = 50;
const TITLE_CHARS = 72;

/** The repo-task/v1 packet (task-row envelope + payload) for one stored
 *  submission. Pure: same record and clock give the same packet. */
export function promptTaskPacket(record: PromptRecord, now: Date = new Date()): Record<string, unknown> {
  const uuid = record.id.startsWith("prompt:") ? record.id.slice("prompt:".length) : record.id;
  const oneLine = record.prompt.replace(/\s+/g, " ").trim();
  const head = oneLine.length > TITLE_CHARS ? `${oneLine.slice(0, TITLE_CHARS - 1)}…` : oneLine;
  return {
    title: `prompt (${record.target}): ${head || record.id}`,
    priority: PROMPT_TASK_PRIORITY,
    dedupe_key: `repo-health:v1:prompt:${PROMPT_TASK_REPO}:submission:${uuid}`,
    payload: {
      schema: "repo-task/v1",
      kind: "prompt",
      repo: PROMPT_TASK_REPO,
      prompt: {
        id: record.id,
        text: record.prompt,
        target: record.target,
        mode: record.mode,
        scope: record.scope,
        page: record.page,
        sectionRef: record.sectionRef,
        threadId: record.threadId,
        replyTo: record.replyTo,
        refs: record.refs,
        attachments: record.attachments,
        ...(record.effort ? { effort: record.effort } : {}),
        ...(record.variant ? { variant: record.variant } : {}),
        ...(record.decision ? { decision: record.decision } : {}),
        answer: { method: "PATCH", path: `/api/prompt/${encodeURIComponent(record.id)}` },
      },
      problem: `Answer PM-stack prompt ${record.id} (target ${record.target}, mode ${record.mode}).`,
      evidence: [`pm-aggregator prompt store record ${record.id}, submitted ${record.createdAt}`],
      acceptance: [`PATCH /api/prompt/${record.id} sets status answered with the answer, or failed with an error.`],
      scope: { include: [], exclude: ["**"] },
      tests: ["none: the written-back answer is the deliverable"],
      risk: { level: "low", flags: [] },
      priority_reason: "PM-stack prompt submission; design #9539 default medium-high",
      timebox_minutes: 20,
      max_attempts: 1000,
      context_refs: ["#10032", "#9539"],
      dedupe: { checked_at: now.toISOString(), basis: "prompt-store submission id is a fresh UUIDv4" },
    },
  };
}

/** The queue task id from `fleet queue enqueue` output, or null. A deduped
 *  enqueue reports the existing task's id the same way. */
export function parseEnqueuedTaskId(stdout: string): string | null {
  const m = stdout.match(/"id"\s*:\s*(\d+)/);
  return m ? m[1] : null;
}

/** Puts one packet on the queue and returns the queue task id. */
export type PromptEnqueuer = (packet: Record<string, unknown>) => Promise<string>;

export type FleetRunner = (argv: string[]) => Promise<string>;

function execRunner(argv: string[]): Promise<string> {
  return new Promise((resolve, reject) => {
    execFile(argv[0], argv.slice(1), { maxBuffer: 16 * 1024 * 1024, timeout: 60_000 }, (error, stdout, stderr) =>
      error ? reject(new Error(`${argv.slice(0, 3).join(" ")} failed: ${stderr || error.message}`)) : resolve(stdout),
    );
  });
}

/** The enqueuer behind the aggregator: writes the packet to a private temp
 *  file and runs `fleet queue enqueue <file> --queue <queue>`. */
export function fleetPromptEnqueuer(opts: { fleetBin: string; queue: string; run?: FleetRunner }): PromptEnqueuer {
  const run = opts.run ?? execRunner;
  return async (packet) => {
    const dir = await mkdtemp(join(tmpdir(), "pm-prompt-task-"));
    try {
      const file = join(dir, "packet.json");
      await writeFile(file, JSON.stringify(packet), { mode: 0o600 });
      const out = await run([opts.fleetBin, "queue", "enqueue", file, "--queue", opts.queue]);
      const id = parseEnqueuedTaskId(out);
      if (!id) throw new Error(`fleet queue enqueue reported no task id: ${out.slice(0, 200)}`);
      return id;
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  };
}

/** Hands a stored submission to the queue and records the queue task id on
 *  it. With no enqueuer the record is returned as stored. A failed enqueue
 *  marks the record failed with the reason, since nothing would ever pick
 *  it up otherwise. */
export async function enqueuePrompt(
  store: PromptsStore,
  record: PromptRecord,
  enqueuer: PromptEnqueuer | null,
  now: Date = new Date(),
): Promise<PromptRecord> {
  if (!enqueuer) return record;
  let queueItemId: string;
  try {
    queueItemId = await enqueuer(promptTaskPacket(record, now));
  } catch (err) {
    const reason = err instanceof Error ? err.message : String(err);
    return (await store.update(record.id, { status: "failed", error: `fleet enqueue failed: ${reason}` })) ?? record;
  }
  return (await store.update(record.id, { queueItemId })) ?? record;
}
