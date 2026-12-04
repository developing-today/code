// POST /sets/<setId>/answers (#13491): the answer write path at the
// edge. Exercises the real Worker fetch handler and its real SQL
// against an in-memory SQLite database standing in for D1, with a
// recording stub standing in for the set's Durable Object,
// following test/definitions.test.ts.
//
// Oracle: an answer the Worker accepts is recorded the way the
// laptop records it — the question's resolution summary joins the
// stored definitions (kind and chosen option labels only, never the
// owner's free text) and one decision-set event per applied ruling
// lands in D1 and is handed to the set's Durable Object — while a
// submission the laptop would refuse (unknown question, bad option,
// empty answer, a question already ruled) applies nothing and says
// why, per submission.
import { Database } from "bun:sqlite";
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import worker from "../src/index.ts";

const SECRET = "test-secret";

class FakeStatement {
  constructor(
    private db: Database,
    private sql: string,
    private args: unknown[] = [],
  ) {}
  bind(...args: unknown[]): FakeStatement {
    return new FakeStatement(this.db, this.sql, args);
  }
  async all<T>(): Promise<{ results: T[] }> {
    return { results: this.db.query(this.sql).all(...(this.args as never[])) as T[] };
  }
  async first<T>(): Promise<T | null> {
    return (this.db.query(this.sql).get(...(this.args as never[])) as T) ?? null;
  }
  async run(): Promise<{ meta: { changes: number } }> {
    const res = this.db.query(this.sql).run(...(this.args as never[]));
    return { meta: { changes: res.changes } };
  }
}

class FakeD1 {
  constructor(private db: Database) {}
  prepare(sql: string): FakeStatement {
    return new FakeStatement(this.db, sql);
  }
  async batch(statements: FakeStatement[]): Promise<{ meta: { changes: number } }[]> {
    const out: { meta: { changes: number } }[] = [];
    for (const s of statements) out.push(await s.run());
    return out;
  }
}

/** The set's Durable Object, as the Worker uses it for fan-out: it
 * records every ingest it is handed and answers the new state. */
class FakeSetObjectNamespace {
  ingested: { setId: string; events: Record<string, unknown>[] }[] = [];
  idFromName(name: string): string {
    return `do:${name}`;
  }
  get(_id: string): { fetch: (url: string, init?: { body?: string }) => Promise<Response> } {
    return {
      fetch: async (_url: string, init?: { body?: string }) => {
        const body = JSON.parse(init?.body ?? "{}") as { setId: string; events: Record<string, unknown>[] };
        this.ingested.push(body);
        return Response.json({ setId: body.setId, fannedOut: body.events.length, delivered: 0 });
      },
    };
  }
}

function makeEnv(): { env: unknown; dos: FakeSetObjectNamespace; db: Database } {
  const db = new Database(":memory:");
  const schema = readFileSync(join(import.meta.dir, "..", "schema.sql"), "utf8");
  db.exec(schema);
  const dos = new FakeSetObjectNamespace();
  return { env: { DB: new FakeD1(db), SET_EVENTS: dos, WEBHOOK_SECRET: SECRET }, dos, db };
}

const call = (env: unknown, method: string, path: string, body?: unknown, secret: string | null = SECRET) =>
  (worker.fetch as (request: Request, env: unknown) => Promise<Response>)(
    new Request(`https://worker${path}`, {
      method,
      headers: {
        ...(secret === null ? {} : { Authorization: `Bearer ${secret}` }),
        ...(body === undefined ? {} : { "Content-Type": "application/json" }),
      },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    }),
    env,
  );

const DOC = {
  setId: "set-a",
  title: "Decisions for lane 2347",
  createdAt: "2026-11-29T10:00:00.000Z",
  publishedAt: "2026-11-29T12:00:00.000Z",
  items: [
    {
      ledgerId: "ledger-1",
      title: "First item",
      group: "Issue rulings",
      links: [],
      questions: [
        {
          qid: "ledger-1#1",
          question: "Ship it?",
          options: [
            { id: "yes", label: "Yes" },
            { id: "no", label: "No" },
          ],
        },
        {
          qid: "ledger-1#2",
          question: "Pick the parts?",
          mode: "multi",
          options: [
            { id: "a", label: "Alpha" },
            { id: "b", label: "Beta" },
          ],
        },
        {
          qid: "ledger-1#3",
          question: "Name it?",
          options: [{ id: "a", label: "Alpha" }],
          resolution: { kind: "answered", optionId: "a", optionLabel: "Alpha", at: "2026-11-29T11:00:00.000Z" },
        },
      ],
    },
  ],
};

async function publish(env: unknown): Promise<void> {
  const put = await call(env, "PUT", "/sets/set-a/definitions", DOC);
  expect(put.status).toBe(200);
}

describe("POST /sets/<setId>/answers", () => {
  test("an accepted answer is recorded in the definitions and as an event, and fanned out", async () => {
    const { env, dos, db } = makeEnv();
    await publish(env);
    const res = await call(env, "POST", "/sets/set-a/answers", {
      submissions: [
        { ledgerId: "ledger-1", qid: "ledger-1#1", kind: "answered", optionId: "yes", freeText: "ship it today" },
      ],
    });
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      outcomes: unknown;
      applied: number;
      eventIds: string[];
      fanout: unknown;
    };
    expect(body.outcomes).toEqual([{ qid: "ledger-1#1", applied: true }]);
    expect(body.applied).toBe(1);
    expect(body.eventIds).toHaveLength(1);
    expect(body.fanout).toMatchObject({ setId: "set-a", fannedOut: 1 });

    // The definitions now carry the ruling as a summary: kind and
    // chosen option labels, and never the owner's free text.
    const get = await call(env, "GET", "/sets/set-a/definitions");
    const doc = (await get.json()) as { items: { questions: Record<string, unknown>[] }[] };
    expect(doc.items[0]?.questions[0]?.resolution).toMatchObject({
      kind: "answered",
      optionId: "yes",
      optionLabel: "Yes",
      optionIds: ["yes"],
      optionLabels: ["Yes"],
    });
    expect(JSON.stringify(doc)).not.toContain("ship it today");

    // The event stands in D1 in the laptop's submit shape, free
    // text included — the log is where the owner's words live.
    const rows = db.query("SELECT event_id, set_id, question_ref, type, payload FROM decision_set_events").all() as {
      event_id: string;
      set_id: string;
      question_ref: string;
      type: string;
      payload: string;
    }[];
    expect(rows).toHaveLength(1);
    expect(rows[0]).toMatchObject({
      event_id: body.eventIds[0],
      set_id: "set-a",
      question_ref: "ledger-1#1",
      type: "submit",
    });
    expect(JSON.parse(rows[0]!.payload)).toEqual({ kind: "answered", optionId: "yes", freeText: "ship it today" });

    // And the set's Durable Object was handed the same event.
    expect(dos.ingested).toHaveLength(1);
    expect(dos.ingested[0]?.events[0]).toMatchObject({ eventId: body.eventIds[0], type: "submit" });
  });

  test("each submission is judged on its own: refusals apply nothing and say why", async () => {
    const { env, db } = makeEnv();
    await publish(env);
    const res = await call(env, "POST", "/sets/set-a/answers", {
      submissions: [
        { ledgerId: "ledger-1", qid: "ledger-1#9", kind: "answered", optionId: "yes" },
        { ledgerId: "ledger-1", qid: "ledger-1#3", kind: "answered", optionId: "a" },
        { ledgerId: "ledger-1", qid: "ledger-1#1", kind: "answered", optionId: "maybe" },
        { ledgerId: "ledger-1", qid: "ledger-1#1", kind: "answered" },
        { ledgerId: "ledger-1", qid: "ledger-1#1", kind: "answered", optionIds: ["yes", "no"] },
        { ledgerId: "ledger-1", qid: "ledger-1#2", kind: "answered", optionIds: ["a", "b"] },
        { ledgerId: "ledger-1", qid: "ledger-1#2", kind: "deferred", lean: "approve" },
      ],
    });
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      outcomes: { qid: string; applied: boolean; reason?: string }[];
      applied: number;
    };
    expect(body.outcomes).toEqual([
      { qid: "ledger-1#9", applied: false, reason: "unknown-question" },
      { qid: "ledger-1#3", applied: false, reason: "already-resolved" },
      { qid: "ledger-1#1", applied: false, reason: "bad-option" },
      { qid: "ledger-1#1", applied: false, reason: "empty-answer" },
      { qid: "ledger-1#1", applied: false, reason: "too-many-options" },
      { qid: "ledger-1#2", applied: true },
      { qid: "ledger-1#2", applied: false, reason: "already-resolved" },
    ]);
    expect(body.applied).toBe(1);
    const rows = db.query("SELECT type FROM decision_set_events").all() as { type: string }[];
    expect(rows).toEqual([{ type: "submit" }]);
  });

  test("a deferral records its lean, and a request-info records no option", async () => {
    const { env } = makeEnv();
    await publish(env);
    const res = await call(env, "POST", "/sets/set-a/answers", {
      submissions: [
        { ledgerId: "ledger-1", qid: "ledger-1#1", kind: "deferred", lean: "skeptical", optionId: "no" },
        { ledgerId: "ledger-1", qid: "ledger-1#2", kind: "request-info", note: "need the cost first" },
      ],
    });
    expect(res.status).toBe(200);
    const get = await call(env, "GET", "/sets/set-a/definitions");
    const doc = (await get.json()) as { items: { questions: Record<string, unknown>[] }[] };
    expect(doc.items[0]?.questions[0]?.resolution).toMatchObject({
      kind: "deferred",
      lean: "skeptical",
      optionId: "no",
      optionLabel: "No",
    });
    expect(doc.items[0]?.questions[1]?.resolution).toMatchObject({ kind: "request-info" });
    // The request-info note is the owner's words: it lives in the
    // event payload, not in the definitions summary.
    expect(JSON.stringify(doc)).not.toContain("need the cost first");
  });

  test("a set with no definitions stored cannot be answered: 404", async () => {
    const { env } = makeEnv();
    const res = await call(env, "POST", "/sets/set-a/answers", {
      submissions: [{ ledgerId: "ledger-1", qid: "ledger-1#1", kind: "answered", optionId: "yes" }],
    });
    expect(res.status).toBe(404);
  });

  test("the route fails closed without the secret, and a malformed batch is a 400", async () => {
    const { env } = makeEnv();
    await publish(env);
    const noSecret = await call(
      env,
      "POST",
      "/sets/set-a/answers",
      { submissions: [{ ledgerId: "ledger-1", qid: "ledger-1#1", kind: "answered", optionId: "yes" }] },
      null,
    );
    expect(noSecret.status).toBe(401);
    const empty = await call(env, "POST", "/sets/set-a/answers", { submissions: [] });
    expect(empty.status).toBe(400);
    const noLean = await call(env, "POST", "/sets/set-a/answers", {
      submissions: [{ ledgerId: "ledger-1", qid: "ledger-1#1", kind: "deferred" }],
    });
    expect(noLean.status).toBe(400);
  });
});
