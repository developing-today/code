// Question definitions publishing (#13491): the aggregator projects
// a stored decision set into the definitions document the
// decision-events Worker stores, and pushes it on the event sync.
//
// Oracle: the projected document carries the set's questions exactly
// (text, options, recommendations, resolution rulings) and provably
// excludes the two things that must never leave the laptop store —
// the set's page token and a resolution's free text — while the
// push addresses the Worker's definitions route with the shared
// secret, beside the /events endpoint the sync is configured with.
import { describe, expect, test } from "bun:test";
import {
  definitionsPublishedAt,
  pushSetDefinitions,
  toSetDefinitions,
  validateSetDefinitions,
  workerBaseFromWebhookUrl,
} from "../src/decision-definitions.ts";
import type { DecisionSet } from "../src/decisions.ts";

const SET: DecisionSet = {
  setId: "set-a",
  title: "Decisions for lane 0647",
  token: "page-authority-token",
  createdAt: "2026-11-29T10:00:00.000Z",
  source: "decisions-ledger",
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
            freeText: "my own words",
            customAnswer: "also mine",
            comment: "a remark of mine",
            at: "2026-11-29T11:00:00.000Z",
            via: "page",
          },
        },
      ],
    },
  ],
};

describe("toSetDefinitions", () => {
  test("carries the questions and rulings; the token and free text never cross", () => {
    const doc = toSetDefinitions(SET, "2026-11-29T11:00:00.000Z");
    expect(doc.setId).toBe("set-a");
    expect(doc.items[0]?.questions[0]).toMatchObject({
      qid: "ledger-1#1",
      question: "Ship it?",
      recommendedOptionIds: ["yes"],
    });
    expect(doc.items[0]?.questions[1]?.resolution).toEqual({
      kind: "answered",
      optionId: "a",
      optionLabel: "Alpha",
      at: "2026-11-29T11:00:00.000Z",
    });
    const wire = JSON.stringify(doc);
    expect(wire).not.toContain("page-authority-token");
    expect(wire).not.toContain("my own words");
    expect(wire).not.toContain("also mine");
    expect(wire).not.toContain("a remark of mine");
    expect(wire).not.toContain("token");
  });

  test("the projection passes the shared validator, which also drops a smuggled token", () => {
    const doc = toSetDefinitions(SET, "2026-11-29T11:00:00.000Z");
    const valid = validateSetDefinitions(doc);
    expect(valid.ok).toBe(true);
    const smuggled = validateSetDefinitions({ ...doc, token: "page-authority-token" });
    expect(smuggled.ok).toBe(true);
    if (smuggled.ok) expect(JSON.stringify(smuggled.value)).not.toContain("page-authority-token");
    expect(validateSetDefinitions({ setId: "set-a" }).ok).toBe(false);
  });
});

describe("definitionsPublishedAt", () => {
  test("is the set's newest content time, stable across calls", () => {
    expect(definitionsPublishedAt(SET)).toBe("2026-11-29T11:00:00.000Z");
    expect(definitionsPublishedAt(SET)).toBe(definitionsPublishedAt(SET));
    const open: DecisionSet = {
      ...SET,
      items: [{ ...SET.items[0]!, questions: [SET.items[0]!.questions[0]!] }],
    };
    expect(definitionsPublishedAt(open)).toBe("2026-11-29T10:00:00.000Z");
  });
});

describe("pushSetDefinitions", () => {
  test("PUTs the document to the set's definitions route, beside /events", async () => {
    const seen: { url: string; init?: RequestInit }[] = [];
    const fetchFn = (async (url: string, init?: RequestInit) => {
      seen.push({ url, init });
      return new Response(JSON.stringify({ setId: "set-a", unchanged: false, questions: 2 }), { status: 200 });
    }) as never;
    const doc = toSetDefinitions(SET, "2026-11-29T11:00:00.000Z");
    const result = await pushSetDefinitions("https://worker.test/events", "the-secret", doc, fetchFn);
    expect(result).toEqual({ setId: "set-a", unchanged: false, questions: 2 });
    expect(seen).toHaveLength(1);
    expect(seen[0]?.url).toBe("https://worker.test/sets/set-a/definitions");
    expect(seen[0]?.init?.method).toBe("PUT");
    expect((seen[0]?.init?.headers as Record<string, string>).Authorization).toBe("Bearer the-secret");
    expect(JSON.parse(seen[0]?.init?.body as string)).toEqual(doc);
  });

  test("a Worker refusal is an error, never a silent success", async () => {
    const fetchFn = (async () => new Response(JSON.stringify({ error: "bad doc" }), { status: 400 })) as never;
    const doc = toSetDefinitions(SET, "2026-11-29T11:00:00.000Z");
    await expect(pushSetDefinitions("https://worker.test/events", "s", doc, fetchFn)).rejects.toThrow(/HTTP 400/);
  });

  test("workerBaseFromWebhookUrl strips the events alias", () => {
    expect(workerBaseFromWebhookUrl("https://w.test/events")).toBe("https://w.test");
    expect(workerBaseFromWebhookUrl("https://w.test/webhook")).toBe("https://w.test");
    expect(workerBaseFromWebhookUrl("https://w.test")).toBe("https://w.test");
    expect(workerBaseFromWebhookUrl("https://w.test/events/")).toBe("https://w.test");
  });
});
