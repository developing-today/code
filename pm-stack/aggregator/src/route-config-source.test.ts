import { describe, expect, test } from "bun:test";
import type { CommandRunner } from "./quota-reweight-pr.ts";
import { describeRouteConfigSource, pathInRepo, readRouteConfig } from "./route-config-source.ts";

const CONFLICTED = '{\n  "x": 1,\n<<<<<<< Updated upstream\n  "y": 2\n=======\n  "y": 3\n>>>>>>> Stashed changes\n}\n';
const COMMITTED = '{ "agent": { "route": { "weights": { "a": 1 } } } }\n';

function fakeGit(responses: Record<string, { code: number; stdout?: string; stderr?: string }>) {
  const calls: string[] = [];
  const runner: CommandRunner = async (cmd, args, opts) => {
    calls.push(`${cmd} ${args.join(" ")} @${opts.cwd}`);
    const r = responses[args[0] as string] ?? { code: 1, stderr: "unexpected" };
    return { code: r.code, stdout: r.stdout ?? "", stderr: r.stderr ?? "" };
  };
  return { runner, calls };
}

describe("pathInRepo", () => {
  test("a file under the root is repo-relative with forward slashes", () => {
    expect(pathInRepo("/r", "/r/.opencode/opencode.jsonc")).toBe(".opencode/opencode.jsonc");
  });
  test("a file outside the root, or the root itself, is not in the repo", () => {
    expect(pathInRepo("/r", "/elsewhere/opencode.jsonc")).toBeNull();
    expect(pathInRepo("/r", "/rx/opencode.jsonc")).toBeNull();
    expect(pathInRepo("/r", "/r")).toBeNull();
  });
});

describe("readRouteConfig (oracle: #13591 — proposals branch from origin/<base>, so the fold reads that copy)", () => {
  test("an in-repo config is read as committed at origin/<base>, never from a conflicted working tree", async () => {
    const { runner, calls } = fakeGit({ fetch: { code: 0 }, show: { code: 0, stdout: COMMITTED } });
    const read = async () => CONFLICTED;
    const got = await readRouteConfig({
      file: "/r/.opencode/opencode.jsonc",
      repoRoot: "/r",
      base: "main",
      runner,
      read,
    });
    expect(got.text).toBe(COMMITTED);
    expect(got.source).toEqual({ kind: "committed", ref: "origin/main", path: ".opencode/opencode.jsonc" });
    expect(calls).toEqual(["git fetch origin main @/r", "git show origin/main:.opencode/opencode.jsonc @/r"]);
    expect(describeRouteConfigSource(got.source)).toBe(
      "route config read as committed at origin/main:.opencode/opencode.jsonc",
    );
  });

  test("a config outside the repo root is the caller's file, read as given with no git call", async () => {
    const { runner, calls } = fakeGit({});
    const got = await readRouteConfig({
      file: "/tmp/fixture.jsonc",
      repoRoot: "/r",
      base: "main",
      runner,
      read: async (p) => `read ${p}`,
    });
    expect(got.text).toBe("read /tmp/fixture.jsonc");
    expect(got.source).toEqual({ kind: "file", path: "/tmp/fixture.jsonc", reason: "outside the repo root" });
    expect(calls).toEqual([]);
  });

  test("when the committed copy cannot be read, the working file is used and the reason is kept", async () => {
    const { runner } = fakeGit({
      fetch: { code: 0 },
      show: { code: 128, stderr: "fatal: path '.opencode/opencode.jsonc' does not exist in 'origin/main'\n" },
    });
    const got = await readRouteConfig({
      file: "/r/.opencode/opencode.jsonc",
      repoRoot: "/r",
      base: "main",
      runner,
      read: async () => COMMITTED,
    });
    expect(got.text).toBe(COMMITTED);
    expect(got.source.kind).toBe("file");
    expect(describeRouteConfigSource(got.source)).toContain("does not exist in 'origin/main'");
  });

  test("a failed fetch skips the show and falls back to the file", async () => {
    const { runner, calls } = fakeGit({ fetch: { code: 128, stderr: "fatal: unable to access remote\n" } });
    const got = await readRouteConfig({
      file: "/r/.opencode/opencode.jsonc",
      repoRoot: "/r",
      base: "next",
      runner,
      read: async () => COMMITTED,
    });
    expect(calls).toEqual(["git fetch origin next @/r"]);
    expect(got.source).toEqual({
      kind: "file",
      path: "/r/.opencode/opencode.jsonc",
      reason: "origin/next:.opencode/opencode.jsonc unreadable (fatal: unable to access remote)",
    });
  });
});
