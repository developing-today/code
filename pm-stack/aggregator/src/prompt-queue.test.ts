import { describe, expect, test } from "bun:test";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { PromptsStore, validateNewPrompt } from "./prompts.ts";
import {
  PROMPT_TASK_PRIORITY,
  enqueuePrompt,
  fleetPromptEnqueuer,
  parseEnqueuedTaskId,
  promptTaskPacket,
} from "./prompt-queue.ts";
import { loadConfig } from "./config.ts";

const UUID_V4 = /^prompt:[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

async function withStore(run: (store: PromptsStore, file: string) => Promise<void>): Promise<void> {
  const dir = await mkdtemp(join(tmpdir(), "prompt-queue-test-"));
  try {
    const file = join(dir, "prompts.json");
    await run(new PromptsStore(file), file);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

function submission(extra: Record<string, unknown> = {}) {
  const parsed = validateNewPrompt({
    scope: "page",
    target: "pool:auto",
    mode: "async",
    page: "queue",
    prompt: "Summarize the current queue health.",
    ...extra,
  });
  if (!parsed.ok) throw new Error(parsed.error);
  return parsed.value;
}

describe("promptTaskPacket (#10032 S1)", () => {
  test("builds a kind: prompt repo-task/v1 packet keyed by the submission id", async () => {
    await withStore(async (store) => {
      const record = await store.add(submission({ effort: "high" }));
      expect(record.id).toMatch(UUID_V4);
      const now = new Date("2026-12-02T00:00:00Z");
      const packet = promptTaskPacket(record, now) as Record<string, any>;
      const uuid = record.id.slice("prompt:".length);
      expect(packet.dedupe_key).toBe(`repo-health:v1:prompt:developing-today/code:submission:${uuid}`);
      expect(packet.priority).toBe(PROMPT_TASK_PRIORITY);
      expect(packet.title).toBe("prompt (pool:auto): Summarize the current queue health.");
      const p = packet.payload;
      expect(p.schema).toBe("repo-task/v1");
      expect(p.kind).toBe("prompt");
      expect(p.prompt.id).toBe(record.id);
      expect(p.prompt.text).toBe(record.prompt);
      expect(p.prompt.target).toBe("pool:auto");
      expect(p.prompt.effort).toBe("high");
      expect(p.prompt.answer).toEqual({ method: "PATCH", path: `/api/prompt/${encodeURIComponent(record.id)}` });
      for (const field of [
        "repo",
        "problem",
        "evidence",
        "acceptance",
        "scope",
        "tests",
        "risk",
        "priority_reason",
        "timebox_minutes",
        "max_attempts",
        "context_refs",
        "dedupe",
      ]) {
        expect(p[field]).toBeDefined();
      }
      expect(p.evidence.length).toBeGreaterThan(0);
      expect(p.acceptance.length).toBeGreaterThan(0);
      expect(p.scope.exclude.length).toBeGreaterThan(0);
      expect(p.dedupe.checked_at).toBe(now.toISOString());
    });
  });

  test("a long prompt is cut to one line in the title", async () => {
    await withStore(async (store) => {
      const record = await store.add(submission({ prompt: `first line\n${"x".repeat(200)}` }));
      const title = (promptTaskPacket(record) as { title: string }).title;
      expect(title).not.toContain("\n");
      expect(title.length).toBeLessThan(110);
      expect(title.endsWith("…")).toBe(true);
    });
  });
});

describe("parseEnqueuedTaskId", () => {
  test("reads the task id from enqueue output", () => {
    expect(parseEnqueuedTaskId('{"ok":true,"id": 26929,"deduped":false}')).toBe("26929");
    expect(parseEnqueuedTaskId("enqueued nothing")).toBeNull();
  });
});

describe("fleetPromptEnqueuer", () => {
  test("runs fleet queue enqueue on a private packet file and returns the id", async () => {
    const calls: { argv: string[]; packet: unknown; mode: number }[] = [];
    const enqueuer = fleetPromptEnqueuer({
      fleetBin: "fleet",
      queue: "prompt-pilot",
      run: async (argv) => {
        const { statSync } = await import("node:fs");
        calls.push({ argv, packet: JSON.parse(await readFile(argv[3], "utf8")), mode: statSync(argv[3]).mode & 0o777 });
        return '{"id": 41}';
      },
    });
    const id = await enqueuer({ title: "t" });
    expect(id).toBe("41");
    expect(calls).toHaveLength(1);
    expect(calls[0].argv.slice(0, 3)).toEqual(["fleet", "queue", "enqueue"]);
    expect(calls[0].argv.slice(4)).toEqual(["--queue", "prompt-pilot"]);
    expect(calls[0].packet).toEqual({ title: "t" });
    expect(calls[0].mode).toBe(0o600);
  });

  test("output without an id is an error", async () => {
    const enqueuer = fleetPromptEnqueuer({ fleetBin: "fleet", queue: "q", run: async () => "nope" });
    await expect(enqueuer({})).rejects.toThrow("no task id");
  });
});

describe("enqueuePrompt", () => {
  test("records the queue item id on the stored submission", async () => {
    await withStore(async (store, file) => {
      const record = await store.add(submission());
      const seen: Record<string, any>[] = [];
      const out = await enqueuePrompt(store, record, async (packet) => {
        seen.push(packet);
        return "26929";
      });
      expect(out.status).toBe("queued");
      expect(out.queueItemId).toBe("26929");
      expect((await store.get(record.id))?.queueItemId).toBe("26929");
      expect(seen[0].payload.prompt.id).toBe(record.id);
      // A fresh store reading the file keeps the id.
      const reread = new PromptsStore(file);
      expect((await reread.get(record.id))?.queueItemId).toBe("26929");
    });
  });

  test("no enqueuer leaves the submission stored only", async () => {
    await withStore(async (store) => {
      const record = await store.add(submission());
      const out = await enqueuePrompt(store, record, null);
      expect(out.status).toBe("queued");
      expect(out.queueItemId).toBeUndefined();
    });
  });

  test("a failed enqueue marks the submission failed with the reason", async () => {
    await withStore(async (store) => {
      const record = await store.add(submission());
      const out = await enqueuePrompt(store, record, async () => {
        throw new Error("queue unreachable");
      });
      expect(out.status).toBe("failed");
      expect(out.error).toBe("fleet enqueue failed: queue unreachable");
      expect(out.queueItemId).toBeUndefined();
    });
  });
});

describe("loadConfig promptQueue", () => {
  test("unset or blank means no queue", () => {
    expect(loadConfig({ PM_AGG_DEV: "1" }).promptQueue).toBeNull();
    expect(loadConfig({ PM_AGG_DEV: "1", PM_AGG_PROMPT_QUEUE: "  " }).promptQueue).toBeNull();
    expect(loadConfig({ PM_AGG_DEV: "1", PM_AGG_PROMPT_QUEUE: " prompt-pilot " }).promptQueue).toBe("prompt-pilot");
  });
});
