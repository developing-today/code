// PUT/GET /sets/<setId>/definitions (#13491): the Worker stores a
// set's question definitions so the edge can read its questions
// while the laptop is away. Exercises the real Worker fetch handler
// and its real SQL against an in-memory SQLite database standing in
// for D1, following test/list-sets.test.ts.
//
// Oracle: what GET returns is exactly the sanitized document PUT
// stored — the questions as published, with the set's page token
// and any answer free text provably absent, because the sanitizer
// (src/definitions.ts) keeps known fields only.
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

function makeEnv(): unknown {
  const db = new Database(":memory:");
  const schema = readFileSync(join(import.meta.dir, "..", "schema.sql"), "utf8");
  db.exec(schema);
  return { DB: new FakeD1(db), SET_EVENTS: {}, WEBHOOK_SECRET: SECRET };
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
  title: "Decisions for lane 0647",
  createdAt: "2026-11-29T10:00:00.000Z",
  publishedAt: "2026-11-29T12:00:00.000Z",
  // The set's page token must never reach the store; the publisher
  // does not send it, and a document that carries one anyway has it
  // dropped by the sanitizer (proven below).
  token: "page-authority-token",
  items: [
    {
      ledgerId: "ledger-1",
      title: "First item",
      group: "Issue rulings",
      links: ["https://example.test/issue/1"],
      questions: [
        {
          qid: "ledger-1#1",
          question: "Ship it?",
          context: "The small one.",
          options: [
            { id: "yes", label: "Yes", tags: ["recommended"] },
            { id: "no", label: "No" },
          ],
          recommendedOptionIds: ["yes"],
        },
        {
          qid: "ledger-1#2",
          question: "Name it?",
          options: [{ id: "a", label: "Alpha" }],
          resolution: {
            kind: "answered",
            optionId: "a",
            optionLabel: "Alpha",
            at: "2026-11-29T11:00:00.000Z",
            // The owner's own words stay on the laptop.
            freeText: "my own words",
            customAnswer: "also mine",
          },
        },
      ],
    },
  ],
};

describe("PUT/GET /sets/<setId>/definitions", () => {
  test("a published document reads back sanitized: no token, no answer free text", async () => {
    const env = makeEnv();
    const put = await call(env, "PUT", "/sets/set-a/definitions", DOC);
    expect(put.status).toBe(200);
    expect(await put.json()).toEqual({
      setId: "set-a",
      publishedAt: "2026-11-29T12:00:00.000Z",
      items: 1,
      questions: 2,
      unchanged: false,
    });
    const get = await call(env, "GET", "/sets/set-a/definitions");
    expect(get.status).toBe(200);
    const body = (await get.json()) as Record<string, unknown> & {
      items: { questions: Record<string, unknown>[] }[];
      storedAt: string;
    };
    expect(body.setId).toBe("set-a");
    expect(body.title).toBe("Decisions for lane 0647");
    expect(typeof body.storedAt).toBe("string");
    expect(JSON.stringify(body)).not.toContain("page-authority-token");
    expect(JSON.stringify(body)).not.toContain("my own words");
    expect(JSON.stringify(body)).not.toContain("also mine");
    const q2 = body.items[0]?.questions[1];
    expect(q2?.resolution).toEqual({
      kind: "answered",
      optionId: "a",
      optionLabel: "Alpha",
      at: "2026-11-29T11:00:00.000Z",
    });
  });

  test("re-publishing identical content is a no-op; changed content replaces", async () => {
    const env = makeEnv();
    await call(env, "PUT", "/sets/set-a/definitions", DOC);
    const again = await call(env, "PUT", "/sets/set-a/definitions", DOC);
    expect(((await again.json()) as { unchanged: boolean }).unchanged).toBe(true);
    const changed = { ...DOC, publishedAt: "2026-11-29T12:30:00.000Z", title: "Renamed set" };
    const put = await call(env, "PUT", "/sets/set-a/definitions", changed);
    expect(((await put.json()) as { unchanged: boolean }).unchanged).toBe(false);
    const get = await call(env, "GET", "/sets/set-a/definitions");
    expect(((await get.json()) as { title: string }).title).toBe("Renamed set");
  });

  test("reads and writes both require the secret", async () => {
    const env = makeEnv();
    expect((await call(env, "PUT", "/sets/set-a/definitions", DOC, null)).status).toBe(401);
    expect((await call(env, "PUT", "/sets/set-a/definitions", DOC, "wrong")).status).toBe(401);
    expect((await call(env, "GET", "/sets/set-a/definitions", undefined, null)).status).toBe(401);
  });

  test("a document for another set, or a malformed one, is refused", async () => {
    const env = makeEnv();
    expect((await call(env, "PUT", "/sets/set-b/definitions", DOC)).status).toBe(400);
    expect((await call(env, "PUT", "/sets/set-a/definitions", { setId: "set-a" })).status).toBe(400);
    const badQuestion = {
      ...DOC,
      items: [{ ledgerId: "l", title: "t", group: "", links: [], questions: [{ qid: "l#1", options: [] }] }],
    };
    expect((await call(env, "PUT", "/sets/set-a/definitions", badQuestion)).status).toBe(400);
  });

  test("an unpublished set reads as 404, not as an empty document", async () => {
    const env = makeEnv();
    const get = await call(env, "GET", "/sets/never-published/definitions");
    expect(get.status).toBe(404);
  });
});
