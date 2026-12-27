// Questions discovery at the edge (#13491, slices 2–4): the edge
// reads the decision sets the decision-events Worker holds —
// GET /sets, then each set's GET /sets/<setId>/state and
// GET /sets/<setId>/definitions — and serves them as the
// questionSets section, with no laptop report in the path.
//
// Oracle: the displayed discovery's rows are exactly the set IDs
// the Worker enumerated, in its order, each carrying the state the
// Worker returned for it and the definitions it stored for it; the
// section says plainly that a set with definitions is answered at
// the edge itself while one without still needs the laptop, and
// a set the Worker holds no definitions for reads as activity
// only, never as an error. Answers submitted at the edge go to the
// Worker's own answers endpoint, secret in hand, and its outcomes
// come back as it judged them.
import { describe, expect, test } from "bun:test";
import { Edge, type KV } from "../edge/src/edge.ts";
import { decisionEventsSource, readQuestionSets, submitQuestionAnswers } from "../edge/src/questions.ts";

const SETS = [
  {
    setId: "set-a",
    events: 3,
    firstTs: "2026-11-26T10:00:00Z",
    lastTs: "2026-11-26T12:00:00Z",
    lastEventId: "e3",
    lastType: "answer",
  },
  {
    setId: "set-b",
    events: 1,
    firstTs: "2026-11-26T11:00:00Z",
    lastTs: "2026-11-26T11:00:00Z",
    lastEventId: "e9",
    lastType: "created",
  },
];
const STATES: Record<string, unknown> = {
  "set-a": {
    setId: "set-a",
    d1Events: 3,
    object: {
      setId: "set-a",
      fannedOut: 3,
      lastEventId: "e3",
      lastType: "answer",
      lastTs: "2026-11-26T12:00:00Z",
      updatedAt: "2026-11-26T12:00:01Z",
      subscribers: 1,
    },
  },
  "set-b": {
    setId: "set-b",
    d1Events: 1,
    object: {
      setId: "set-b",
      fannedOut: 1,
      lastEventId: "e9",
      lastType: "created",
      lastTs: "2026-11-26T11:00:00Z",
      updatedAt: "2026-11-26T11:00:01Z",
      subscribers: 0,
    },
  },
};

const DEFINITIONS: Record<string, unknown> = {
  "set-a": {
    setId: "set-a",
    title: "Decisions for the fleet",
    createdAt: "2026-11-26T09:00:00Z",
    publishedAt: "2026-11-26T11:30:00Z",
    storedAt: "2026-11-26T11:30:05Z",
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
            recommendedOptionIds: ["yes"],
          },
          {
            qid: "ledger-1#2",
            question: "Name it?",
            options: [{ id: "a", label: "Alpha" }],
            resolution: { kind: "answered", optionId: "a", optionLabel: "Alpha", at: "2026-11-26T11:00:00Z" },
          },
        ],
      },
    ],
  },
};

/** The decision-events Worker, fixture-backed: it records how it was
 * asked (the secret must travel as a Bearer token) and answers the
 * enumeration, per-set state and per-set definitions above.
 * `failState` names a set whose state read fails; `failList` fails
 * the enumeration itself; `withDefinitions` serves the definitions
 * document for the sets named (any other set's definitions read is
 * the Worker's 404: not published). */
function workerFetch(options: { failState?: string; failList?: boolean; withDefinitions?: string[] } = {}) {
  const asked: { url: string; authorization?: string }[] = [];
  const fetchImpl = (async (url: string, init?: { headers?: Record<string, string> }) => {
    asked.push({ url, authorization: init?.headers?.Authorization });
    if (url === "https://decision-events.test/sets") {
      if (options.failList) return { ok: false, status: 401, json: async () => ({ error: "unauthorized" }) };
      return { ok: true, status: 200, json: async () => ({ count: SETS.length, sets: SETS }) };
    }
    const stateMatch = /^https:\/\/decision-events\.test\/sets\/([^/]+)\/state$/.exec(url);
    if (stateMatch) {
      const setId = decodeURIComponent(stateMatch[1] as string);
      if (setId === options.failState) return { ok: false, status: 500, json: async () => ({}) };
      return { ok: true, status: 200, json: async () => STATES[setId] };
    }
    const defsMatch = /^https:\/\/decision-events\.test\/sets\/([^/]+)\/definitions$/.exec(url);
    if (defsMatch) {
      const setId = decodeURIComponent(defsMatch[1] as string);
      if (options.withDefinitions?.includes(setId)) {
        return { ok: true, status: 200, json: async () => DEFINITIONS[setId] };
      }
      return { ok: false, status: 404, json: async () => ({ error: "no definitions stored for this set" }) };
    }
    throw new Error(`unexpected fetch ${url}`);
  }) as never;
  return { asked, fetchImpl };
}

const SOURCE = { url: "https://decision-events.test", secret: "de-test-secret" };

describe("readQuestionSets", () => {
  test("the discovery matches the Worker's sets and their state, in its order", async () => {
    const { asked, fetchImpl } = workerFetch();
    const found = await readQuestionSets(SOURCE, fetchImpl);
    expect(found.source).toBe("decision-events");
    expect(found.laptopRequired).toBe(false);
    // This fixture's Worker holds no definitions: the section is
    // activity only, and says the questions still need the laptop.
    expect(found.definitions).toBe("unavailable");
    expect(found.note).toContain("still need the laptop");
    expect(found.sets.map((s) => s.definitions)).toEqual([null, null]);
    expect(found.sets.map((s) => s.setId)).toEqual(["set-a", "set-b"]);
    expect(found.sets[0]).toMatchObject({ events: 3, lastType: "answer", lastEventId: "e3" });
    expect(found.sets[0]?.state).toEqual({
      fannedOut: 3,
      lastEventId: "e3",
      lastType: "answer",
      lastTs: "2026-11-26T12:00:00Z",
      updatedAt: "2026-11-26T12:00:01Z",
      subscribers: 1,
      d1Events: 3,
    });
    expect(found.sets[1]?.state?.fannedOut).toBe(1);
    // Every call carried the secret as a Bearer token.
    expect(asked.map((a) => a.authorization)).toEqual([
      "Bearer de-test-secret",
      "Bearer de-test-secret",
      "Bearer de-test-secret",
      "Bearer de-test-secret",
      "Bearer de-test-secret",
    ]);
  });

  test("a set's published definitions are carried: its questions, readable with no machine", async () => {
    const { fetchImpl } = workerFetch({ withDefinitions: ["set-a"] });
    const found = await readQuestionSets(SOURCE, fetchImpl);
    expect(found.definitions).toBe("worker");
    expect(found.note).toContain("an answer is recorded by the Worker itself");
    const withDefs = found.sets[0]?.definitions;
    expect(withDefs?.title).toBe("Decisions for the fleet");
    expect(withDefs?.items[0]?.questions.map((q) => q.question)).toEqual(["Ship it?", "Name it?"]);
    expect(withDefs?.items[0]?.questions[0]?.recommendedOptionIds).toEqual(["yes"]);
    expect(withDefs?.items[0]?.questions[1]?.resolution).toEqual({
      kind: "answered",
      optionId: "a",
      optionLabel: "Alpha",
      at: "2026-11-26T11:00:00Z",
    });
    // The unpublished set reads as activity only — null, no error.
    expect(found.sets[1]?.definitions).toBeNull();
    expect(found.sets[1]?.definitionsError).toBeUndefined();
  });

  test("one set's failed state read keeps the set listed, with the reason", async () => {
    const { fetchImpl } = workerFetch({ failState: "set-b" });
    const found = await readQuestionSets(SOURCE, fetchImpl);
    expect(found.sets.map((s) => s.setId)).toEqual(["set-a", "set-b"]);
    expect(found.sets[1]?.state).toBeNull();
    expect(found.sets[1]?.stateError).toContain("500");
  });

  test("a failed enumeration fails the read: there is no discovery without the list", async () => {
    const { fetchImpl } = workerFetch({ failList: true });
    await expect(readQuestionSets(SOURCE, fetchImpl)).rejects.toThrow(/answered 401/);
  });
});

describe("the edge, with the laptop away", () => {
  test("the questionSets section is read from the Worker, not from a machine report", async () => {
    const { asked, fetchImpl } = workerFetch();
    const stored = new Map<string, unknown>();
    // A machine said who may sign in once (its config), and nothing
    // more: no section of any kind was ever reported by a machine.
    stored.set("cfg", {
      owners: ["owner@example.com"],
      certNames: [],
      issuers: [],
      repo: "developing-today/code",
      queue: "repo-health-code-pilot",
      androidPackage: "today.developing.pmconsole",
      androidFingerprints: [],
      androidApp: false,
      queueDbUrl: "https://queue.test",
      queueTokenName: "queue-token",
      promptLabel: "user/prompt",
      needsRepos: [],
    });
    const kv: KV = {
      get: async (key) => structuredClone(stored.get(key)),
      put: async (key, value) => {
        stored.set(key, structuredClone(value));
      },
      delete: async (key) => {
        stored.delete(key);
      },
    };
    const edge = new Edge({
      kv,
      now: () => Date.parse("2026-11-26T13:00:00Z"),
      fetchImpl: fetchImpl as never,
      direct: {
        enabled: true,
        githubToken: "gh-test",
        queueToken: "queue-test",
        decisionEvents: SOURCE,
        fetchImpl: fetchImpl as never,
      },
    });
    await edge.docs.refresh("questionSets");
    const found = edge.docs.good("questionSets") as { sets: { setId: string }[] } | null;
    // The oracle: the section the app draws is the Worker's sets,
    // IDs and state as it returned them, with the laptop never asked.
    expect(found?.sets.map((s) => s.setId)).toEqual(["set-a", "set-b"]);
    const assembled = JSON.parse((await edge.docs.doc("questions")).body) as {
      questionSets?: {
        source: string;
        laptopRequired: boolean;
        definitions: string;
        note: string;
        sets: { setId: string; state: unknown }[];
      };
    };
    expect(assembled.questionSets).toMatchObject({
      source: "decision-events",
      laptopRequired: false,
      definitions: "unavailable",
      note: expect.stringContaining("still need the laptop"),
    });
    expect(assembled.questionSets?.sets.map((s) => s.setId)).toEqual(["set-a", "set-b"]);
    expect(assembled.questionSets?.sets.map((s) => s.state)).toEqual([
      {
        fannedOut: 3,
        lastEventId: "e3",
        lastType: "answer",
        lastTs: "2026-11-26T12:00:00Z",
        updatedAt: "2026-11-26T12:00:01Z",
        subscribers: 1,
        d1Events: 3,
      },
      {
        fannedOut: 1,
        lastEventId: "e9",
        lastType: "created",
        lastTs: "2026-11-26T11:00:00Z",
        updatedAt: "2026-11-26T11:00:01Z",
        subscribers: 0,
        d1Events: 1,
      },
    ]);
    expect(asked.map((a) => a.url)).toEqual([
      "https://decision-events.test/sets",
      "https://decision-events.test/sets/set-a/state",
      "https://decision-events.test/sets/set-a/definitions",
      "https://decision-events.test/sets/set-b/state",
      "https://decision-events.test/sets/set-b/definitions",
    ]);
    const health = edge.docs.snapshot().find((s) => s.name === "questionSets");
    expect(health?.error).toBeNull();
  });
});

// #13503: the console binds to decision-events as a service. With no
// address given, questions are read through that binding, with the same
// secret, and the internet is never asked. The oracle is the stand-in
// Worker's answers, reached only through a binding-shaped fetch that
// takes a Request, as Cloudflare's does.
describe("questions through the decision-events binding", () => {
  test("which way the edge reads: an address where given, else the binding, never without the secret", () => {
    const binding = { fetch: async () => new Response("{}") };
    expect(decisionEventsSource({})).toBeUndefined();
    expect(decisionEventsSource({ DECISION_EVENTS: binding })).toBeUndefined();
    expect(decisionEventsSource({ DECISION_EVENTS_URL: "https://x.test" })).toBeUndefined();
    expect(decisionEventsSource({ DECISION_EVENTS_SECRET: "s" })).toBeUndefined();
    expect(
      decisionEventsSource({
        DECISION_EVENTS: binding,
        DECISION_EVENTS_URL: "https://x.test",
        DECISION_EVENTS_SECRET: "s",
      }),
    ).toEqual({
      url: "https://x.test",
      secret: "s",
    });
    const bound = decisionEventsSource({ DECISION_EVENTS: binding, DECISION_EVENTS_SECRET: "s" });
    expect(bound).toMatchObject({ url: "https://decision-events.internal", secret: "s" });
    expect(typeof bound?.fetch).toBe("function");
  });

  test("the edge reads questions through the binding, secret in hand, and never over the internet", async () => {
    const { asked, fetchImpl } = workerFetch();
    // The binding: a Request in, the stand-in Worker's answer out.
    const viaBinding: Request[] = [];
    const binding = {
      fetch: async (request: Request) => {
        viaBinding.push(request);
        const url = request.url.replace("https://decision-events.internal", "https://decision-events.test");
        const answer = (await (
          fetchImpl as unknown as (u: string, i: unknown) => Promise<{ status: number; json(): Promise<unknown> }>
        )(url, {
          headers: { Authorization: request.headers.get("Authorization") ?? undefined },
        })) as { status: number; json(): Promise<unknown> };
        return Response.json(await answer.json(), { status: answer.status });
      },
    };
    const source = decisionEventsSource({ DECISION_EVENTS: binding, DECISION_EVENTS_SECRET: "de-test-secret" });
    if (!source) throw new Error("no source");
    const internet = async (url: string) => {
      throw new Error(`the internet was asked for ${url}`);
    };
    const stored = new Map<string, unknown>();
    stored.set("cfg", {
      owners: ["owner@example.com"],
      certNames: [],
      issuers: [],
      repo: "developing-today/code",
      queue: "repo-health-code-pilot",
      androidPackage: "today.developing.pmconsole",
      androidFingerprints: [],
      androidApp: false,
      queueDbUrl: "https://queue.test",
      queueTokenName: "queue-token",
      promptLabel: "user/prompt",
      needsRepos: [],
    });
    const kv: KV = {
      get: async (key) => structuredClone(stored.get(key)),
      put: async (key, value) => {
        stored.set(key, structuredClone(value));
      },
      delete: async (key) => {
        stored.delete(key);
      },
    };
    const edge = new Edge({
      kv,
      now: () => Date.parse("2026-11-26T13:00:00Z"),
      fetchImpl: internet as never,
      direct: {
        enabled: true,
        githubToken: "gh-test",
        queueToken: "queue-test",
        decisionEvents: source,
        fetchImpl: internet as never,
      },
    });
    await edge.docs.refresh("questionSets");
    const found = edge.docs.good("questionSets") as { sets: { setId: string }[] } | null;
    expect(found?.sets.map((s) => s.setId)).toEqual(["set-a", "set-b"]);
    expect(viaBinding.map((r) => new URL(r.url).pathname)).toEqual([
      "/sets",
      "/sets/set-a/state",
      "/sets/set-a/definitions",
      "/sets/set-b/state",
      "/sets/set-b/definitions",
    ]);
    expect(viaBinding.every((r) => r.headers.get("Authorization") === "Bearer de-test-secret")).toBe(true);
    expect(asked).toHaveLength(5);
    expect(edge.docs.snapshot().find((s) => s.name === "questionSets")?.error).toBeNull();
  });
});

describe("submitQuestionAnswers", () => {
  test("the submissions go to the Worker's answers endpoint, secret in hand, and its outcomes come back", async () => {
    const asked: { url: string; method?: string; authorization?: string; body?: string }[] = [];
    const fetchImpl = (async (
      url: string,
      init?: { method?: string; headers?: Record<string, string>; body?: string },
    ) => {
      asked.push({ url, method: init?.method, authorization: init?.headers?.Authorization, body: init?.body });
      return {
        ok: true,
        status: 200,
        json: async () => ({
          setId: "set-a",
          outcomes: [
            { qid: "ledger-1#1", applied: true },
            { qid: "ledger-1#2", applied: false, reason: "already-resolved" },
          ],
          applied: 1,
          eventIds: ["edge-event-1"],
          fanout: { setId: "set-a", fannedOut: 1 },
        }),
      };
    }) as never;
    const submissions = [
      { ledgerId: "ledger-1", qid: "ledger-1#1", kind: "answered", optionId: "yes" },
      { ledgerId: "ledger-1", qid: "ledger-1#2", kind: "answered", optionId: "a" },
    ] as const;
    const result = await submitQuestionAnswers(SOURCE, "set-a", [...submissions], fetchImpl);
    expect(asked).toEqual([
      {
        url: "https://decision-events.test/sets/set-a/answers",
        method: "POST",
        authorization: "Bearer de-test-secret",
        body: JSON.stringify({ submissions }),
      },
    ]);
    expect(result).toEqual({
      setId: "set-a",
      outcomes: [
        { qid: "ledger-1#1", applied: true },
        { qid: "ledger-1#2", applied: false, reason: "already-resolved" },
      ],
      applied: 1,
      eventIds: ["edge-event-1"],
    });
  });

  test("a set the Worker holds no definitions for answers 404, and the submit throws: nothing was recorded", async () => {
    const fetchImpl = (async () => ({
      ok: false,
      status: 404,
      json: async () => ({ error: "no definitions stored for this set" }),
    })) as never;
    await expect(
      submitQuestionAnswers(
        SOURCE,
        "set-b",
        [{ ledgerId: "ledger-1", qid: "ledger-1#1", kind: "answered", optionId: "yes" }],
        fetchImpl,
      ),
    ).rejects.toThrow(/answered 404/);
  });
});
