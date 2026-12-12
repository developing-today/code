// Pinning tests for #1480 phase 1: the intake harness must never silently
// skip new issues and the watermark must advance only after a successful
// pass — forward only, never backward, never from a corrupt state.
import { describe, expect, test } from "bun:test";
import { chmod, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  INTAKE_COMMENT_MARKER,
  INTAKE_REPOS,
  advanceWatermark,
  classifyCommentAuthor,
  commentIssueNumber,
  isIntakeIssue,
  loadState,
  saveState,
  selectNewComments,
  selectNewIssues,
  shapeIntakeItem,
} from "../src/intake.ts";

const script = join(import.meta.dir, "../scripts/gh-intake-poll.ts");

async function runScript(
  args: string[],
  env: Record<string, string> = {},
): Promise<{ code: number; stderr: string; stdout: string }> {
  const proc = Bun.spawn([process.execPath, script, ...args], {
    env: { ...process.env, ...env } as Record<string, string>,
    stdout: "pipe",
    stderr: "pipe",
  });
  const [stdout, stderr] = await Promise.all([new Response(proc.stdout).text(), new Response(proc.stderr).text()]);
  return { code: await proc.exited, stdout, stderr };
}

describe("intake watermark guards (#1480)", () => {
  test("loadState rejects non-JSON, missing, and invalid watermarks", () => {
    expect(() => loadState("not json")).toThrow();
    expect(() => loadState("{}")).toThrow();
    expect(() => loadState('{"watermark":"yesterday"}')).toThrow();
    expect(() => loadState('{"watermark":"2026-11-24"}')).toThrow();
    expect(loadState('{"watermark":"2026-11-24T00:00:00Z"}')).toEqual({ watermark: "2026-11-24T00:00:00Z" });
  });

  test("advanceWatermark moves forward only", () => {
    const current = { watermark: "2026-11-24T10:00:00Z" };
    expect(advanceWatermark(current, "2026-11-24T11:00:00Z")).toEqual({ watermark: "2026-11-24T11:00:00Z" });
    expect(() => advanceWatermark(current, "2026-11-24T10:00:00Z")).toThrow();
    expect(() => advanceWatermark(current, "2026-11-24T09:00:00Z")).toThrow();
    expect(() => advanceWatermark(current, "soon")).toThrow();
  });

  test("saveState round-trips through loadState", () => {
    expect(loadState(saveState({ watermark: "2026-11-24T10:00:00Z" }))).toEqual({ watermark: "2026-11-24T10:00:00Z" });
  });
});

describe("intake issue selection (#1480)", () => {
  const mark = "2026-11-24T10:00:00Z";
  const older = { number: 1, title: "old", created_at: "2026-11-24T09:00:00Z", labels: [] };
  const atMark = { number: 2, title: "edge", created_at: mark, labels: [] };
  const newer = { number: 3, title: "new", created_at: "2026-11-24T11:00:00Z", labels: [{ name: "kind/bug" }] };
  const pr = { number: 4, title: "a pr", created_at: "2026-11-24T12:00:00Z", pull_request: {}, labels: [] };

  test("isIntakeIssue skips PRs and malformed rows", () => {
    expect(isIntakeIssue(newer)).toBe(true);
    expect(isIntakeIssue(pr)).toBe(false);
    expect(isIntakeIssue({})).toBe(false);
    expect(isIntakeIssue({ number: 5, created_at: "bogus" })).toBe(false);
  });

  test("selectNewIssues takes strictly-after-watermark, oldest first, PRs excluded", () => {
    const items = selectNewIssues("developing-today/code", [newer, pr, older, atMark], mark);
    expect(items.map((i) => i.ref)).toEqual(["developing-today/code#3"]);
  });

  test("shapeIntakeItem carries the repo-qualified ref and label names", () => {
    const item = shapeIntakeItem("developing-today/code", newer);
    expect(item.ref).toBe("developing-today/code#3");
    expect(item.labels).toEqual(["kind/bug"]);
  });
});

describe("gh-intake-poll CLI guards (#1480)", () => {
  test("unknown subcommand and missing subcommand exit 2 before any network", async () => {
    for (const args of [[], ["frobnicate"]]) {
      const r = await runScript(args);
      expect(r.code).toBe(2);
      expect(r.stderr).toContain("usage:");
    }
  });

  test("poll without a state file refuses a silent epoch", async () => {
    const dir = await mkdtemp(join(tmpdir(), "intake-1480-"));
    try {
      const r = await runScript(["poll", "--state", join(dir, "missing.json")]);
      expect(r.code).toBe(2);
      expect(r.stderr).toContain("--since");
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test("poll parses every option before state reads or API calls", async () => {
    for (const args of [
      ["--bogus"],
      ["--since", ""],
      ["--since", "2026-11-24", "--state", "missing.json"],
      ["--state", "one.json", "--state", "two.json"],
      ["--repos", "developing-today/code,"],
    ]) {
      const r = await runScript(["poll", ...args]);
      expect(r.code).toBe(2);
      expect(r.stderr).toContain("usage:");
    }
  });

  test("poll refuses to return a partial window after its pagination limit", async () => {
    const dir = await mkdtemp(join(tmpdir(), "intake-1480-pages-"));
    try {
      const bin = join(dir, "bin");
      await mkdir(bin);
      const page = join(dir, "page.json");
      await writeFile(
        page,
        JSON.stringify(
          Array.from({ length: 100 }, (_, index) => ({
            number: index + 1,
            created_at: "2026-11-24T11:00:00Z",
          })),
        ),
      );
      const gh = join(bin, "gh");
      await writeFile(gh, `#!/usr/bin/env bash\ncat ${JSON.stringify(page)}\n`);
      await chmod(gh, 0o755);

      const r = await runScript(["poll", "--since", "2026-11-24T10:00:00Z", "--repos", "developing-today/code"], {
        PATH: `${bin}:${process.env.PATH ?? ""}`,
      });
      expect(r.code).toBe(1);
      const output = JSON.parse(r.stdout);
      expect(output.errors[0].error).toContain("exceeded 1000 issue results");
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test("advance refuses backward moves and writes forward moves", async () => {
    const dir = await mkdtemp(join(tmpdir(), "intake-1480-"));
    try {
      const state = join(dir, "intake-state.json");
      await writeFile(state, saveState({ watermark: "2026-11-24T10:00:00Z" }));
      const back = await runScript(["advance", "--to", "2026-11-24T09:00:00Z", "--state", state]);
      expect(back.code).toBe(2);
      expect(JSON.parse(await readFile(state, "utf8"))).toEqual({ watermark: "2026-11-24T10:00:00Z" });
      const fwd = await runScript(["advance", "--to", "2026-11-24T11:00:00Z", "--state", state]);
      expect(fwd.code).toBe(0);
      expect(JSON.parse(await readFile(state, "utf8"))).toEqual({ watermark: "2026-11-24T11:00:00Z" });
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test("advance rejects invalid timestamps before reading state", async () => {
    const dir = await mkdtemp(join(tmpdir(), "intake-1480-invalid-advance-"));
    try {
      const r = await runScript(["advance", "--to", "2026-11-24", "--state", join(dir, "missing.json")]);
      expect(r.code).toBe(2);
      expect(r.stderr).toContain("--to is not a valid timestamp");
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test("the four repos are exactly the intake universe", () => {
    expect([...INTAKE_REPOS]).toEqual([
      "developing-today/code",
      "developing-today/opencode",
      "developing-today/openchamber",
      "dezren39/nix",
    ]);
  });
});

describe("intake comment selection (#1480 phase 2)", () => {
  const mark = "2026-11-24T10:00:00Z";
  const url = (n: number) => `https://api.github.com/repos/developing-today/code/issues/${n}`;
  const comment = (
    id: number,
    issue: number,
    login: string,
    body: string,
    created = "2026-11-24T11:00:00Z",
    type = "User",
  ) => ({
    id,
    user: { login, type },
    created_at: created,
    html_url: `https://github.com/developing-today/code/issues/${issue}#issuecomment-${id}`,
    issue_url: url(issue),
    body,
  });
  const facts = new Map([
    [10, { open: true, isPullRequest: false }],
    [11, { open: false, isPullRequest: false }],
    [12, { open: true, isPullRequest: true }],
  ]);

  test("the owner's human comment is a directive; anyone else's is assessed", () => {
    const { items } = selectNewComments(
      "developing-today/code",
      [
        comment(2, 10, "someone", "this is fixed now"),
        comment(1, 10, "dezren39", "make this priority/high this week", "2026-11-24T10:30:00Z"),
      ],
      mark,
      facts,
    );
    expect(items.map((i) => [i.commentId, i.route, i.authorKind])).toEqual([
      [1, "directive", "owner"],
      [2, "assess", "other"],
    ]);
    expect(items[0]!.ref).toBe("developing-today/code#10");
  });

  test("machine-written comments are counted, not returned, even under the owner's login", () => {
    const { items, skipped } = selectNewComments(
      "developing-today/code",
      [
        comment(3, 10, "developing-today-fleet[bot]", "status"),
        comment(4, 10, "renovate", "bump", undefined, "Bot"),
        comment(5, 10, "dezren39", "agent-note:v1\nstate: triaged"),
        comment(6, 10, "dezren39", `Assessed. ${INTAKE_COMMENT_MARKER}`),
        comment(7, 10, "dezren39", "Claimed by lane 8, 2026-12-02T19:00Z"),
        comment(8, 10, "dezren39", "Done.\n\n---\n_Generated by [Claude Code](https://claude.ai/code)_"),
      ],
      mark,
      facts,
    );
    expect(items).toEqual([]);
    expect(skipped.bot).toBe(2);
    expect(skipped.agent).toBe(4);
  });

  test("only new comments on open issues: old, closed, PR and unresolved ones are excluded", () => {
    const { items, skipped } = selectNewComments(
      "developing-today/code",
      [
        comment(20, 10, "someone", "before", mark),
        comment(21, 11, "someone", "closed issue"),
        comment(22, 12, "someone", "pr review"),
        comment(23, 99, "someone", "unknown issue"),
        { id: 24, created_at: "bogus", issue_url: url(10) },
      ],
      mark,
      facts,
    );
    expect(items).toEqual([]);
    expect(skipped).toEqual({ bot: 0, agent: 0, closedIssue: 1, pullRequest: 1, unknownIssue: 1 });
  });

  test("a comment repeated across pages is returned once", () => {
    const c = comment(30, 10, "someone", "hello");
    expect(selectNewComments("developing-today/code", [c, c], mark, facts).items).toHaveLength(1);
  });

  test("classifyCommentAuthor and commentIssueNumber read the raw row", () => {
    expect(classifyCommentAuthor(comment(1, 10, "dezren39", "please"))).toBe("owner");
    expect(classifyCommentAuthor(comment(1, 10, "someone", "## Issue census — today"))).toBe("agent");
    expect(commentIssueNumber({ issue_url: url(42) })).toBe(42);
    expect(commentIssueNumber({})).toBeNull();
  });
});
