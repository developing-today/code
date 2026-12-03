import { describe, expect, test } from "bun:test";
import {
  DEFAULT_AGGREGATOR_BASE,
  type FetchLike,
  parsePromptAnswerArgs,
  promptAnswerRequest,
  sendPromptAnswer,
} from "./prompt-answer.ts";

const ID = "prompt:2f0c7f1e-6c1b-4a3e-9d4b-1f2e3d4c5b6a";

describe("parsePromptAnswerArgs", () => {
  test("an answer with the default base", () => {
    const r = parsePromptAnswerArgs([ID, "--answer", "42"]);
    expect(r).toEqual({
      ok: true,
      value: { id: ID, base: DEFAULT_AGGREGATOR_BASE, answer: "42", answerFile: undefined, error: undefined },
    });
  });

  test("an answer file and an explicit base, in any order", () => {
    const r = parsePromptAnswerArgs(["--base", "https://agg.example", "--answer-file", "/tmp/a.md", ID]);
    expect(r.ok && r.value).toMatchObject({ id: ID, base: "https://agg.example", answerFile: "/tmp/a.md" });
  });

  test("answer and error text may start with dashes", () => {
    expect(parsePromptAnswerArgs([ID, "--answer", "-- a list"]).ok).toBe(true);
    expect(parsePromptAnswerArgs([ID, "--error", "--timeout hit"]).ok).toBe(true);
  });

  test.each([
    [[], "missing prompt id"],
    [["--answer", "x"], "missing prompt id"],
    [[ID], "exactly one"],
    [[ID, "--answer", "x", "--error", "y"], "exactly one"],
    [[ID, "--answer", "x", "--answer", "y"], "duplicate --answer"],
    [[ID, "--answer", ""], "--answer requires a value"],
    [[ID, "--answer"], "--answer requires a value"],
    [[ID, "--answer-file", "--base"], "--answer-file requires a value"],
    [[ID, "other", "--answer", "x"], "unexpected argument"],
    [[ID, "--answr", "x"], "unknown flag"],
    [[ID, "--answer", "x", "--base", "not a url"], "--base is not a URL"],
    [[ID, "--answer", "x", "--base", "file:///etc"], "http or https"],
  ] as const)("refuses %j", (argv, message) => {
    const r = parsePromptAnswerArgs(argv);
    expect(r.ok).toBe(false);
    if (!r.ok) expect(r.error).toContain(message);
  });
});

describe("promptAnswerRequest", () => {
  test("an answer PATCHes status answered with the text, id encoded", () => {
    const { url, init } = promptAnswerRequest("http://127.0.0.1:4870", ID, { kind: "answered", answer: "done" });
    expect(url).toBe(`http://127.0.0.1:4870/api/prompt/${encodeURIComponent(ID)}`);
    expect(init.method).toBe("PATCH");
    expect(JSON.parse(init.body)).toEqual({ status: "answered", answer: "done" });
  });

  test("a failure PATCHes status failed with the reason", () => {
    const { init } = promptAnswerRequest("http://h", ID, { kind: "failed", error: "no model" });
    expect(JSON.parse(init.body)).toEqual({ status: "failed", error: "no model" });
  });
});

function fakeFetch(status: number, body: string): { fn: FetchLike; calls: string[] } {
  const calls: string[] = [];
  return {
    calls,
    fn: async (url) => {
      calls.push(url);
      return { status, text: async () => body };
    },
  };
}

describe("sendPromptAnswer", () => {
  test("succeeds when the prompt reads back with the asked status", async () => {
    const f = fakeFetch(200, JSON.stringify({ prompt: { id: ID, status: "answered" } }));
    const r = await sendPromptAnswer(f.fn, "http://h", ID, { kind: "answered", answer: "x" });
    expect(r).toEqual({ ok: true, status: "answered" });
    expect(f.calls).toHaveLength(1);
  });

  test("a 404 names the missing prompt", async () => {
    const r = await sendPromptAnswer(fakeFetch(404, "{}").fn, "http://h", ID, { kind: "answered", answer: "x" });
    expect(r).toEqual({ ok: false, error: `prompt ${ID} not found` });
  });

  test("another error status is a failure with the body excerpt", async () => {
    const r = await sendPromptAnswer(fakeFetch(500, "boom").fn, "http://h", ID, { kind: "failed", error: "e" });
    expect(r.ok).toBe(false);
    if (!r.ok) expect(r.error).toContain("HTTP 500: boom");
  });

  test("a reply whose status did not change is a failure, not a silent success", async () => {
    const f = fakeFetch(200, JSON.stringify({ prompt: { id: ID, status: "queued" } }));
    const r = await sendPromptAnswer(f.fn, "http://h", ID, { kind: "answered", answer: "x" });
    expect(r.ok).toBe(false);
    if (!r.ok) expect(r.error).toContain('reads "queued"');
  });

  test("a network error is reported", async () => {
    const fn: FetchLike = async () => {
      throw new Error("connection refused");
    };
    const r = await sendPromptAnswer(fn, "http://h", ID, { kind: "answered", answer: "x" });
    expect(r).toEqual({ ok: false, error: "request failed: connection refused" });
  });

  test("a non-JSON reply is reported", async () => {
    const r = await sendPromptAnswer(fakeFetch(200, "<html>").fn, "http://h", ID, { kind: "answered", answer: "x" });
    expect(r).toEqual({ ok: false, error: "aggregator reply was not JSON" });
  });
});
