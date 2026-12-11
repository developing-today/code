// The app's choices for something he sends (public/ask-options.js) are
// the server's (src/filing.ts): the same urgencies and importances, the
// same claim number for each pair, and whatever the app sends is taken.
// The oracle is the server's own filingOptions, which is what refuses an
// action; the app checks first so that a prompt kept in the outbox while
// offline is never refused when it is finally sent.
import { describe, expect, test } from "bun:test";
import {
  ASK_SCALE,
  askBlocker,
  askChoices,
  askForm,
  askMoreSet,
  askPriority,
  askWhere,
  IMPORTANCES,
  URGENCIES,
} from "../public/ask-options.js";
import {
  claimPriority,
  DEFAULT_OPTIONS,
  filingOptions,
  IMPORTANCES as I,
  parseBlocker,
  SCALE,
  URGENCIES as U,
} from "../src/filing.ts";

const REPO = "developing-today/code";
const refused = (args: Record<string, unknown>) => {
  try {
    filingOptions(args, REPO);
    return false;
  } catch {
    return true;
  }
};

describe("what he chooses when he sends something", () => {
  test("the choices and the claim number for each are the server's", () => {
    expect(ASK_SCALE).toEqual([...SCALE]);
    expect(URGENCIES.map((u) => [u.id, u.label, u.said])).toEqual(U.map((u) => [...u]));
    expect(IMPORTANCES.map((i) => [i.id, i.label])).toEqual(I.map((i) => [...i]));
    for (const u of URGENCIES) {
      for (const i of IMPORTANCES) {
        expect(askPriority(u.id, i.id)).toBe(claimPriority(u.id as never, i.id as never));
      }
    }
  });

  test("as he finds it, nothing is sent but the words: now, critical, the top of the queue", () => {
    expect(askChoices(askForm())).toEqual({ args: {} });
    expect(filingOptions({}, REPO)).toEqual({ ...DEFAULT_OPTIONS, blockers: [], metadata: {} });
    expect(askWhere(askForm())).toBe("Queue priority 10 (critical), picked up next, ahead of everything waiting");
    expect(askWhere({ urgency: "week", importance: "low" })).toBe("Queue priority 70 (low), picked up this week");
    expect(askMoreSet(askForm())).toBe(0);
  });

  test("whatever the app sends, the server takes, and means the same by it", () => {
    const forms = [
      { urgency: "today" },
      { importance: "low", urgency: "later" },
      { due: "2026-12-01" },
      { blockers: "#12\nPR #45\n developing-today/nix#3 , task 6789\nhttps://github.com/developing-today/code/pull/9" },
      { blockers: "#12\n#12" },
      { note: "  after the docs  " },
      { note: "x".repeat(2000), names: [["k", "v".repeat(200)]] },
      {
        names: [
          ["area", "join"],
          ["", ""],
          ["owner.ref", "x y"],
        ],
      },
      {
        urgency: "week",
        importance: "high",
        due: "2026-11-30",
        blockers: "pull request #7",
        note: "n",
        names: [["k", "v"]],
      },
    ];
    for (const form of forms) {
      const chosen = askChoices({ ...askForm(), ...form });
      if (!("args" in chosen)) throw new Error(`the app refused ${JSON.stringify(form)}: ${chosen.problem}`);
      const options = filingOptions(chosen.args, REPO);
      expect(options.urgency).toBe((form.urgency ?? "now") as never);
      expect(options.importance).toBe((form.importance ?? "critical") as never);
      expect(options.due).toBe(form.due ?? null);
      expect(options.note).toBe((form.note ?? "").trim());
    }
    const all = askChoices({ ...askForm(), ...forms[3] }) as { args: { blockers: string[] } };
    expect(filingOptions(all.args, REPO).blockers).toEqual([
      { kind: "issue", repo: REPO, number: 12 },
      { kind: "pr", repo: REPO, number: 45 },
      { kind: "issue", repo: "developing-today/nix", number: 3 },
      { kind: "task", task_id: 6789 },
      { kind: "pr", repo: REPO, number: 9 },
    ]);
  });

  test("what the server would refuse, the app refuses first, and says what is wrong", () => {
    const cases: [Record<string, unknown>, Record<string, unknown>][] = [
      [{ urgency: "yesterday" }, { urgency: "yesterday" }],
      [{ importance: "huge" }, { importance: "huge" }],
      [{ due: "2026-02-30" }, { due: "2026-02-30" }],
      [{ due: "soon" }, { due: "soon" }],
      [{ blockers: "the thing" }, { blockers: ["the thing"] }],
      [
        { blockers: "#1\n#2\n#3\n#4\n#5\n#6\n#7\n#8\n#9" },
        { blockers: ["#1", "#2", "#3", "#4", "#5", "#6", "#7", "#8", "#9"] },
      ],
      [{ note: "x".repeat(2001) }, { note: "x".repeat(2001) }],
      [{ names: [["a b", "c"]] }, { metadata: { "a b": "c" } }],
      [{ names: [["k", "v".repeat(201)]] }, { metadata: { k: "v".repeat(201) } }],
      [
        { names: Array.from({ length: 13 }, (_, n) => [`k${n}`, "v"]) },
        { metadata: Object.fromEntries(Array.from({ length: 13 }, (_, n) => [`k${n}`, "v"])) },
      ],
      // Each within its own limit, and too many bytes together for the task.
      [
        { note: "😀".repeat(1000), names: Array.from({ length: 12 }, (_, n) => [`k${n}`, "é".repeat(200)]) },
        {
          note: "😀".repeat(1000),
          metadata: Object.fromEntries(Array.from({ length: 12 }, (_, n) => [`k${n}`, "é".repeat(200)])),
        },
      ],
    ];
    for (const [form, args] of cases) {
      expect([form, refused(args)]).toEqual([form, true]);
      const chosen = askChoices({ ...askForm(), ...form });
      expect([form, "problem" in chosen]).toEqual([form, true]);
      expect((chosen as { problem: string }).problem.length).toBeGreaterThan(5);
    }
    // A value with no name has nowhere to go.
    expect(askChoices({ ...askForm(), names: [["", "v"]] })).toEqual({ problem: "Each value needs a name" });
  });

  test("a line names something to wait for exactly when the server can read it", () => {
    for (const line of [
      "#1",
      "PR #2",
      "pr#3",
      "pull request #4",
      "owner/repo#5",
      "PR owner/repo#6",
      "task 7",
      "task #8",
      "Task8",
      "https://github.com/o/r/issues/9",
      "https://github.com/o/r/pull/10/",
      "https://github.com/o/r/pull/10#discussion",
      "#",
      "12",
      "issue 12",
      "https://gitlab.com/o/r/issues/1",
      "owner#1",
      "task",
      "#1234567890",
      "#0",
      "task 0",
      "PR #007",
      "https://github.com/o/r/issues/0",
    ]) {
      expect([line, askBlocker(line)]).toEqual([line, parseBlocker(line, REPO) !== null]);
    }
  });
});
