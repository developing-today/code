// What the owner chooses when he sends something to be done
// (src/filing.ts): how soon and how much it matters as the queue's one
// claim number, the day it is wanted by, what it waits for, a note and
// names of his own.
//
// Oracles: the queue's own enqueue verb (the shared engine the edge
// files through, pkgs/fleet/hosted-worker/src/queue.ts) for whether a
// packet carrying his choices is one the queue takes and where it puts
// it; the queue's own scale and label names, read from that engine; and
// worked examples for what is said back to him.
import { describe, expect, test } from "bun:test";
import { executeQueueVerb, nativeQueueEnv } from "../../../pkgs/fleet/hosted-worker/src/queue.ts";
import { FixtureQueueStore } from "../../../pkgs/fleet/hosted-worker/src/queue-store.ts";
import {
  PRIORITY_MAX as QUEUE_PRIORITY_MAX,
  PRIORITY_MIN as QUEUE_PRIORITY_MIN,
} from "../../../pkgs/fleet/hosted-worker/src/queue-validate.ts";
import { OpError } from "../src/errors.ts";
import {
  blockerSaid,
  category,
  claimPriority,
  DEFAULT_OPTIONS,
  type FilingOptions,
  filingOptions,
  IMPORTANCES,
  isPlain,
  optionArgs,
  ownerBlock,
  ownerLines,
  parseBlocker,
  rankLabel,
  SCALE,
  URGENCIES,
  waiting,
} from "../src/filing.ts";
import { promptPacket } from "../src/work.ts";

const REPO = "developing-today/code";
const QUEUE = "repo-health-code-pilot";
const AT = "2026-11-24T12:00:00.000Z";
const NOW = Date.parse(AT);
const refusal = (args: Record<string, unknown>) => {
  try {
    filingOptions(args, REPO);
    return null;
  } catch (error) {
    return error instanceof OpError ? [error.status, error.message] : ["not an OpError", String(error)];
  }
};
const everything: FilingOptions = {
  urgency: "week",
  importance: "low",
  due: "2026-12-01",
  blockers: [
    { kind: "issue", repo: REPO, number: 12 },
    { kind: "pr", repo: REPO, number: 45 },
    { kind: "issue", repo: "developing-today/nix", number: 3 },
    { kind: "task", task_id: 6789 },
  ],
  note: "after the docs",
  metadata: { area: "join", "owner.ref": "x y" },
};

describe("how soon and how much it matters are the queue's one claim number", () => {
  test("left alone it is the top of the queue; each step of either moves it one place down the queue's numeric range", () => {
    // The validator accepts integer priorities in a range, not a closed set
    // of urgency bands. Every value emitted by this console's choice grid
    // must satisfy that current queue contract.
    expect(QUEUE_PRIORITY_MIN).toBe(1);
    expect(QUEUE_PRIORITY_MAX).toBe(999);
    expect([...SCALE].every((priority) => priority >= QUEUE_PRIORITY_MIN && priority <= QUEUE_PRIORITY_MAX)).toBe(true);
    expect(claimPriority(DEFAULT_OPTIONS.urgency, DEFAULT_OPTIONS.importance)).toBe(10);
    // Worked by hand: the place is the sum of the two steps.
    expect(URGENCIES.map((u) => IMPORTANCES.map((i) => claimPriority(u[0], i[0])))).toEqual([
      [10, 20, 30, 40],
      [20, 30, 40, 50],
      [30, 40, 50, 70],
      [40, 50, 70, 90],
    ]);
    expect([10, 20, 30, 40, 50, 70, 90].map(category)).toEqual([
      "critical",
      "high",
      "high",
      "normal",
      "normal",
      "low",
      "low",
    ]);
  });

  // The queue moves a task whose issue is labelled `expedite` to the
  // expedite band, whatever its packet said. So only the top of the
  // queue is labelled that; any other choice gets the queue's own label
  // for its priority.
  test("only the top of the queue is labelled expedite", () => {
    expect([...SCALE].map(rankLabel)).toEqual([
      "expedite",
      "priority/high",
      "priority/high",
      "priority/normal",
      "priority/normal",
      "priority/low",
      "priority/low",
    ]);
  });

  test("the queue takes a packet with any of his choices, and puts it where he said", async () => {
    const env = nativeQueueEnv(() => NOW / 1000);
    for (const u of URGENCIES) {
      for (const i of IMPORTANCES) {
        const options: FilingOptions = { ...everything, urgency: u[0], importance: i[0] };
        const packet = promptPacket(REPO, QUEUE, 456, "Please do the work", AT, "task", options);
        const dry = await executeQueueVerb(
          new FixtureQueueStore(),
          "enqueue",
          { queue: QUEUE, packet, dry_run: true },
          env,
        );
        expect([u[0], i[0], dry.ok, dry.errors ?? null]).toEqual([u[0], i[0], true, null]);
        expect((dry.task as { priority: number }).priority).toBe(claimPriority(u[0], i[0]));
        expect((dry.task as { payload: { owner: unknown } }).payload.owner).toEqual(
          ownerBlock(options, claimPriority(u[0], i[0])),
        );
      }
    }
    // Even with the issue's own label read back from the mirror, as the
    // queue reads it for a reply: no band moves it.
    const store = new FixtureQueueStore();
    store.seedMirrorLabels(REPO, 456, ["owner/prompt", rankLabel(70)]);
    const low = promptPacket(REPO, QUEUE, 456, "x", AT, "task", {
      ...DEFAULT_OPTIONS,
      urgency: "later",
      importance: "normal",
    });
    const filed = await executeQueueVerb(store, "enqueue", { queue: QUEUE, packet: low }, env);
    expect((filed.row as { priority: number }).priority).toBe(70);
  });

  test("a plain send makes the packet it always made", () => {
    const plain = promptPacket(REPO, QUEUE, 456, "Please do the work", AT);
    expect(promptPacket(REPO, QUEUE, 456, "Please do the work", AT, "task", DEFAULT_OPTIONS)).toEqual(plain);
    expect(plain.priority).toBe(10);
    expect("owner" in plain.payload).toBe(false);
    expect(plain.payload.priority_reason).toBe("Owner prompt from the console: top band (10).");
    expect(isPlain(DEFAULT_OPTIONS)).toBe(true);
    expect(isPlain({ ...DEFAULT_OPTIONS, note: "n" })).toBe(false);
  });
});

describe("his choices, as an action's arguments", () => {
  test("nothing given is the default; what is given is read", () => {
    expect(filingOptions({}, REPO)).toEqual({ ...DEFAULT_OPTIONS });
    expect(
      filingOptions(
        {
          urgency: "week",
          importance: "low",
          due: "2026-12-01",
          blockers: ["#12", "PR #45", "developing-today/nix#3", "task 6789", "#12"],
          note: "  after the docs  ",
          metadata: { area: "join", "owner.ref": "x y" },
        },
        REPO,
      ),
    ).toEqual(everything);
  });

  test("they go to a machine and come back the same", () => {
    expect(optionArgs(DEFAULT_OPTIONS, REPO)).toEqual({});
    const sent = optionArgs(everything, REPO);
    expect(sent).toEqual({
      urgency: "week",
      importance: "low",
      due: "2026-12-01",
      blockers: ["#12", "PR #45", "developing-today/nix#3", "task 6789"],
      note: "after the docs",
      metadata: { area: "join", "owner.ref": "x y" },
    });
    expect(filingOptions(sent, REPO)).toEqual(everything);
  });

  test("what is not a choice is refused, saying which", () => {
    expect(refusal({ urgency: "yesterday" })).toEqual([400, "urgency: one of now, today, week, later"]);
    expect(refusal({ importance: 3 })).toEqual([400, "importance: one of critical, high, normal, low"]);
    expect(refusal({ due: "soon" })).toEqual([400, "due: a day, as YYYY-MM-DD"]);
    expect(refusal({ due: "2026-02-30" })).toEqual([400, "due: a day, as YYYY-MM-DD"]);
    expect(refusal({ blockers: "#1" })).toEqual([400, "blockers: a list"]);
    expect(refusal({ blockers: ["#1", "#2", "#3", "#4", "#5", "#6", "#7", "#8", "#9"] })).toEqual([
      400,
      "blockers: at most 8",
    ]);
    expect(refusal({ blockers: ["the thing"] })?.[0]).toBe(400);
    expect(refusal({ blockers: [12] })?.[0]).toBe(400);
    expect(refusal({ note: "x".repeat(2001) })).toEqual([400, "note: at most 2000 characters"]);
    expect(refusal({ metadata: ["a"] })).toEqual([400, "metadata: names and values"]);
    expect(refusal({ metadata: { "a b": "c" } })?.[0]).toBe(400);
    expect(refusal({ metadata: { a: 1 } })?.[0]).toBe(400);
    expect(refusal({ metadata: { a: "v".repeat(201) } })?.[0]).toBe(400);
    expect(refusal({ metadata: Object.fromEntries(Array.from({ length: 13 }, (_, n) => [`k${n}`, "v"])) })).toEqual([
      400,
      "metadata: at most 12 names",
    ]);
    // The edges that are taken.
    expect(refusal({ note: "x".repeat(2000), due: "", metadata: { a: "v".repeat(200) } })).toBeNull();
    expect(refusal({ blockers: ["#1", "#2", "#3", "#4", "#5", "#6", "#7", "#8"] })).toBeNull();
  });

  test("something to wait for is read as he writes it", () => {
    const read = (text: string) => parseBlocker(text, REPO);
    expect(read("#123")).toEqual({ kind: "issue", repo: REPO, number: 123 });
    expect(read(" PR #45 ")).toEqual({ kind: "pr", repo: REPO, number: 45 });
    expect(read("pull request #45")).toEqual({ kind: "pr", repo: REPO, number: 45 });
    expect(read("o/r#6")).toEqual({ kind: "issue", repo: "o/r", number: 6 });
    expect(read("pr o/r#6")).toEqual({ kind: "pr", repo: "o/r", number: 6 });
    expect(read("task 6789")).toEqual({ kind: "task", task_id: 6789 });
    expect(read("Task #6789")).toEqual({ kind: "task", task_id: 6789 });
    expect(read("https://github.com/o/r/issues/9")).toEqual({ kind: "issue", repo: "o/r", number: 9 });
    expect(read("https://github.com/o/r/pull/10/#discussion_r1")).toEqual({ kind: "pr", repo: "o/r", number: 10 });
    for (const not of [
      "",
      "123",
      "issue 12",
      "#0",
      "task 0",
      "#-1",
      "https://gitlab.com/o/r/issues/1",
      "o#1",
      "#1 #2",
    ]) {
      expect([not, read(not)]).toEqual([not, null]);
    }
    expect(everything.blockers.map((b) => blockerSaid(b, REPO))).toEqual([
      "#12",
      "pull request #45",
      "developing-today/nix#3",
      "task 6789",
    ]);
  });
});

describe("his choices, said back", () => {
  test("the issue says only what is not the default", () => {
    expect(ownerLines(DEFAULT_OPTIONS, REPO)).toEqual([]);
    expect(ownerLines(everything, REPO)).toEqual([
      "**Urgency:** This week · **Importance:** Low · queue priority 70",
      "**Wanted by:** 2026-12-01",
      "**Waits for:** #12, pull request #45, developing-today/nix#3, task 6789",
      "**Note:** after the docs",
      "**Metadata:** area=join; owner.ref=x y",
    ]);
    expect(ownerLines({ ...DEFAULT_OPTIONS, due: "2026-12-01" }, REPO)).toEqual(["**Wanted by:** 2026-12-01"]);
  });

  test("the task carries every choice for whoever takes it", () => {
    expect(ownerBlock(everything, 70)).toEqual({
      urgency: "week",
      importance: "low",
      priority: 70,
      due: "2026-12-01",
      blockers: everything.blockers,
      note: "after the docs",
      metadata: { area: "join", "owner.ref": "x y" },
    });
    expect(ownerBlock({ ...DEFAULT_OPTIONS, urgency: "today" }, 20)).toEqual({
      urgency: "today",
      importance: "critical",
      priority: 20,
    });
  });

  // Worked by hand: looked at again at once and every 15 minutes, and
  // waited for at most 7 days (the queue's longest).
  test("what a waiting task carries, worked by hand", () => {
    const w = waiting(everything.blockers.slice(0, 1), REPO, new Date(NOW));
    expect(w.row).toEqual({
      status: "blocked",
      blocked_deps: [
        {
          kind: "issue",
          state: "open",
          reason: "the owner said to wait for it",
          recorded_by: "pm-console",
          recorded_at: "2026-11-24T12:00:00Z",
          last_checked_at: null,
          last_observed: null,
          repo: REPO,
          number: 12,
        },
      ],
      dep_next_recheck_at: "2026-11-24T12:00:00Z",
      dep_blocked_until: "2026-12-01T12:00:00Z",
      dep_recheck_seconds: 900,
    });
    expect(w.mark).toEqual({ blocker: "waits for #12", reason_class: "dependency", blocked_via: "owner" });
    expect(w.at).toBe("2026-11-24T12:00:00Z");
  });
});
