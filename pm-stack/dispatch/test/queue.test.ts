import { afterEach, describe, expect, test } from "bun:test";
import { ClaimLostError, QueueClient, QueueError } from "../src/queue.ts";
import type { Packet } from "../src/packet.ts";

// #9028: the queue client talks to the fleet queue broker, not
// PostgREST. These tests stub fetch at the broker boundary: every
// call is a POST to a broker verb path with the X-Agent-Token header,
// and every answer is a broker envelope ({ok, row|rows, error}).

const origFetch = globalThis.fetch;
afterEach(() => {
  globalThis.fetch = origFetch;
});

interface SeenCall {
  url: string;
  body: Record<string, unknown>;
  token: string | null;
}

function stubBroker(handler: (path: string, body: Record<string, unknown>) => unknown) {
  const calls: SeenCall[] = [];
  globalThis.fetch = (async (input: unknown, init?: { headers?: Record<string, string>; body?: string }) => {
    const url = String(input);
    const body = JSON.parse(init?.body ?? "{}") as Record<string, unknown>;
    calls.push({ url, body, token: init?.headers?.["X-Agent-Token"] ?? null });
    const path = new URL(url).pathname;
    return Response.json(handler(path, body));
  }) as typeof fetch;
  return calls;
}

const packet = {
  title: "t",
  body: "b",
  priority: 30,
  dedupe_key: "k",
  payload: { schema: "repo-task/v1" },
} as unknown as Packet;
const row7 = { id: 7, queue: "repo-health-code-pilot", status: "queued", dedupe_key: "k" };

describe("broker enqueue", () => {
  test("posts the packet to /enqueue with the mapped queue and the broker token", async () => {
    const calls = stubBroker((path) => {
      expect(path).toBe("/enqueue");
      return { ok: true, row: row7 };
    });
    const client = new QueueClient("http://broker.test", "tok-1");
    const row = await client.enqueue(packet, "developing-today/code");
    expect(row.id).toBe(7);
    expect(calls[0].body.queue).toBe("repo-health-code-pilot");
    expect((calls[0].body.packet as Packet).dedupe_key).toBe("k");
    expect(calls[0].token).toBe("tok-1");
  });

  test("an HTTP 404 from /enqueue preserves its upstream status and response body", async () => {
    globalThis.fetch = (async (input: unknown) => {
      expect(String(input)).toBe("http://broker.test/enqueue");
      return new Response('{"error":"not found"}', { status: 404 });
    }) as typeof fetch;
    const client = new QueueClient("http://broker.test", "tok-1");

    const error = await client.enqueue(packet, "developing-today/code").catch((e) => e);

    expect(error).toBeInstanceOf(QueueError);
    expect((error as QueueError).httpStatus).toBe(404);
    expect((error as QueueError & { upstreamStatus?: number }).upstreamStatus).toBe(404);
    expect((error as Error).message).toBe('queue broker /enqueue failed (HTTP 404): {"error":"not found"}');
  });

  test("a broker validation refusal is a QueueError carrying its message", async () => {
    stubBroker(() => ({ ok: false, exit: 2, error: "packet validation failed (1 error(s))" }));
    const client = new QueueClient("http://broker.test", "tok-1");
    await expect(client.enqueue(packet, "developing-today/code")).rejects.toThrow("packet validation failed");
  });

  test("an envelope whose row is not a task row is a QueueError, never a phantom row", async () => {
    stubBroker(() => ({ ok: true, row: "nope" }));
    const client = new QueueClient("http://broker.test", "tok-1");
    await expect(client.enqueue(packet, "developing-today/code")).rejects.toBeInstanceOf(QueueError);
  });

  test("an unmapped repo is refused before any broker call", async () => {
    const calls = stubBroker(() => ({ ok: true, row: row7 }));
    const client = new QueueClient("http://broker.test", "tok-1");
    await expect(client.enqueue(packet, "nobody/nothing")).rejects.toThrow("no queue mapped");
    expect(calls).toHaveLength(0);
  });
});

describe("broker claimTask (claim-flow, #10737 + #9028)", () => {
  test("claims the exact enqueued row and binds the session in one call", async () => {
    const calls = stubBroker((path) => {
      expect(path).toBe("/claim-flow");
      return { ok: true, row: { ...row7, status: "claimed" } };
    });
    const client = new QueueClient("http://broker.test", "tok-1");
    const row = await client.claimTask(row7 as never, "ses_1", "tester", 3600);
    expect(row.status).toBe("claimed");
    expect(calls[0].body).toMatchObject({
      task_id: 7,
      worker: "dispatch-opencode",
      queue: "repo-health-code-pilot",
      session_id: "ses_1",
      launched_by: "tester",
      lease_seconds: 3600,
    });
  });

  test("a null row (another worker claimed it first) is ClaimLostError", async () => {
    stubBroker(() => ({ ok: true, row: null }));
    const client = new QueueClient("http://broker.test", "tok-1");
    const err = await client.claimTask(row7 as never, "ses_1", "tester", 3600).catch((e) => e);
    expect(err).toBeInstanceOf(ClaimLostError);
    expect((err as ClaimLostError).taskId).toBe(7);
  });

  test("a lost claim-flow response reconciles and finishes this session's committed claim", async () => {
    const paths: string[] = [];
    const bound = { ...row7, status: "claimed", progress: { session_id: "ses_1" } };
    const calls = stubBroker((path) => {
      paths.push(path);
      if (path === "/claim-flow") throw new DOMException("The operation timed out", "TimeoutError");
      if (path === "/list") return { ok: true, rows: [bound], total: 1 };
      return { ok: true, row: { task_id: 7, session_id: "ses_1" } };
    });
    const client = new QueueClient("http://broker.test", "tok-1");

    const row = await client.claimTask(row7 as never, "ses_1", "tester", 3600);

    expect(row.status).toBe("claimed");
    expect(paths).toEqual(["/claim-flow", "/list", "/lane", "/bind", "/list"]);
    expect(calls.find((c) => c.url.endsWith("/bind"))?.body).toMatchObject({
      task_id: 7,
      worker: "dispatch-opencode",
      session_id: "ses_1",
      launched_by: "tester",
    });
  });

  test("a lost claim-flow response does not adopt another session's claim", async () => {
    const paths: string[] = [];
    const calls = stubBroker((path) => {
      paths.push(path);
      if (path === "/claim-flow") throw new DOMException("The operation timed out", "TimeoutError");
      return {
        ok: true,
        rows: [{ ...row7, status: "claimed", progress: { session_id: "ses_other" } }],
        total: 1,
      };
    });
    const client = new QueueClient("http://broker.test", "tok-1");

    const err = await client.claimTask(row7 as never, "ses_1", "tester", 3600).catch((e) => e);

    expect(err).toBeInstanceOf(QueueError);
    expect((err as QueueError).outcomeUnknown).toBe(true);
    expect(paths).toEqual(["/claim-flow", "/list"]);
    expect(calls).toHaveLength(2);
  });

  test("a bind-step partial throws — the session binding is the point of the claim", async () => {
    stubBroker(() => ({
      ok: true,
      row: { ...row7, status: "claimed" },
      claim_flow_partial: { step: "bind", error: "no lane ledger" },
    }));
    const client = new QueueClient("http://broker.test", "tok-1");
    await expect(client.claimTask(row7 as never, "ses_1", "tester", 3600)).rejects.toThrow("bind failed");
  });

  test("a lane-step partial is noted on the task and the claim still returns", async () => {
    const calls = stubBroker((path) => {
      if (path === "/claim-flow") {
        return {
          ok: true,
          row: { ...row7, status: "claimed" },
          claim_flow_partial: { step: "lane", error: "lane rpc 500" },
        };
      }
      return { ok: true, row: { ...row7, status: "claimed" } };
    });
    const client = new QueueClient("http://broker.test", "tok-1");
    const row = await client.claimTask(row7 as never, "ses_1", "tester", 3600);
    expect(row.status).toBe("claimed");
    const note = calls.find((c) => c.url.endsWith("/checkpoint"));
    expect(note).toBeTruthy();
    expect((note!.body.progress as { last_error: string }).last_error).toContain("lane rpc 500");
  });
});

describe("broker reads", () => {
  test("getTask returns the row, and null only for a successful empty result", async () => {
    stubBroker(() => ({ ok: true, rows: [row7], total: 1 }));
    const client = new QueueClient("http://broker.test", "tok-1");
    expect((await client.getTask(7))?.id).toBe(7);
    stubBroker(() => ({ ok: true, rows: [], total: 0 }));
    expect(await client.getTask(7)).toBeNull();
  });

  test("getTask throws QueueError on a broker refusal — a failed lookup is not a missing task", async () => {
    stubBroker(() => ({ ok: false, error: "broker down" }));
    const client = new QueueClient("http://broker.test", "tok-1");
    await expect(client.getTask(7)).rejects.toBeInstanceOf(QueueError);
  });

  test("findByDedupeKey finds the row and degrades to null on a broker failure (#4661)", async () => {
    stubBroker(() => ({ ok: true, rows: [row7], total: 1 }));
    const client = new QueueClient("http://broker.test", "tok-1");
    expect((await client.findByDedupeKey("k"))?.id).toBe(7);
    stubBroker(() => ({ ok: false, error: "broker down" }));
    expect(await client.findByDedupeKey("k")).toBeNull();
  });

  test("findTaskBySessionId: one exact broker call, live before cleared (#5555/#21696)", async () => {
    // Oracle: #21696 acceptance - 1 call (was up to 320), live/cleared/
    // none/late-status, and no substring or other-session row returned.
    const live = { ...row7, id: 8, status: "claimed", progress: { session_id: "ses_x" } };
    const cleared = { ...row7, id: 9, status: "done", progress: { session_cleared: { session_id: "ses_x" } } };
    const old = { ...row7, id: 10, status: "done", progress: { session_cleared: { session_id: "ses_old" } } };
    const all = [cleared, live, old];
    const calls = stubBroker((_path, body) => {
      const rows = all.filter((r) => {
        const p = r.progress as Record<string, any>;
        return p.session_id === body.session_id || p.session_cleared?.session_id === body.session_id;
      });
      return { ok: true, rows, total: rows.length };
    });
    const client = new QueueClient("http://broker.test", "tok-1");
    expect((await client.findTaskBySessionId("ses_x"))?.id).toBe(8);
    expect(calls).toHaveLength(1);
    expect(calls[0].body).toMatchObject({ session_id: "ses_x", rich: true });
    expect((await client.findTaskBySessionId("ses_old"))?.id).toBe(10);
    expect(await client.findTaskBySessionId("ses_")).toBeNull();
    expect(calls).toHaveLength(3);
  });

  test("findTaskBySessionId fails closed if an old broker ignores the filter (#21696)", async () => {
    stubBroker(() => ({ ok: true, rows: [row7], total: 1 }));
    const client = new QueueClient("http://broker.test", "tok-1");
    await expect(client.findTaskBySessionId("ses_x")).rejects.toBeInstanceOf(QueueError);
  });

  test("findTaskBySessionId fails closed on a broker refusal (it backs the repo gate)", async () => {
    stubBroker(() => ({ ok: false, error: "broker down" }));
    const client = new QueueClient("http://broker.test", "tok-1");
    await expect(client.findTaskBySessionId("ses_x")).rejects.toBeInstanceOf(QueueError);
  });
});

describe("broker notes and cancels", () => {
  test("noteTask records the note as a checkpoint progress merge", async () => {
    const calls = stubBroker(() => ({ ok: true, row: { ...row7, status: "claimed" } }));
    const client = new QueueClient("http://broker.test", "tok-1");
    await client.noteTask(7, "lane assignment failed (launch unaffected): x");
    expect(calls[0].url).toContain("/checkpoint");
    expect(calls[0].body).toMatchObject({ task_id: 7, worker: "dispatch-opencode", stage: "dispatch_note" });
    expect((calls[0].body.progress as { dispatch_note: string }).dispatch_note).toContain("lane assignment failed");
  });

  test("cancelTask posts /cancel with the required terminal resolution", async () => {
    const calls = stubBroker(() => ({ ok: true, row: { ...row7, status: "cancelled" } }));
    const client = new QueueClient("http://broker.test", "tok-1");
    await client.cancelTask(7, "dispatch launch failed: boom");
    expect(calls[0].url).toContain("/cancel");
    expect(calls[0].body).toMatchObject({
      task_id: 7,
      reason: "dispatch launch failed: boom",
      resolution: "wontfix",
      substatus: "decided_by_agent",
    });
  });

  test("a transport failure is a QueueError, not a silent success", async () => {
    globalThis.fetch = (async () => {
      throw new Error("connect refused");
    }) as unknown as typeof fetch;
    const client = new QueueClient("http://broker.test", "tok-1");
    await expect(client.getTask(7)).rejects.toBeInstanceOf(QueueError);
  });
});

describe("broker recordOrigination (#16909 R2b)", () => {
  test("posts the mapping to /origination-record with the broker token", async () => {
    const calls = stubBroker(() => ({ ok: true, row: { openclaw_context_id: "ctx-1" }, created: true }));
    const client = new QueueClient("http://broker.test", "tok-1");
    await client.recordOrigination({
      openclawContextId: "ctx-1",
      opencodeSessionId: "ses_9",
      worker: "dispatch-opencode",
      startedAt: "2026-12-01T00:00:00.000Z",
    });
    expect(calls).toHaveLength(1);
    expect(calls[0]!.url).toContain("/origination-record");
    expect(calls[0]!.token).toBe("tok-1");
    expect(calls[0]!.body).toEqual({
      openclaw_context_id: "ctx-1",
      opencode_session_id: "ses_9",
      worker: "dispatch-opencode",
      started_at: "2026-12-01T00:00:00.000Z",
    });
  });

  test("omits started_at when not supplied (the broker stamps its own clock)", async () => {
    const calls = stubBroker(() => ({ ok: true, row: {}, created: true }));
    const client = new QueueClient("http://broker.test", "tok-1");
    await client.recordOrigination({ openclawContextId: "ctx-1", opencodeSessionId: "ses_9", worker: "w" });
    expect(calls[0]!.body).not.toHaveProperty("started_at");
  });

  test("a broker refusal is a QueueError carrying its message (callers guard it)", async () => {
    stubBroker(() => ({ ok: false, error: "origination-record: worker is required and must not be empty" }));
    const client = new QueueClient("http://broker.test", "tok-1");
    const err = await client
      .recordOrigination({ openclawContextId: "ctx-1", opencodeSessionId: "ses_9", worker: "w" })
      .catch((e) => e);
    expect(err).toBeInstanceOf(QueueError);
    expect((err as Error).message).toContain("worker is required");
  });
});
