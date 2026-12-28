// Oracle: #3352 operator-script argument contract — every argument is
// accounted for before any file read; unknown flag, typo'd flag and a
// present-but-valueless option are the same event (exit 2). And the
// script header's exit map: 0 ready, 2 usage/unreadable artifact, 3 gate
// unmet. Fixtures mirror the deployed S3-only build and main's S4 build
// exactly as in actions-exec-apply-proof.test.ts.
import { describe, expect, test } from "bun:test";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

const SCRIPT = join(import.meta.dir, "..", "scripts", "verify-actions-exec-apply.mjs");
const APPLIER = "export function runApplierTick() {}\n";
const S4 = `${APPLIER}export function applyRetryDelayMs(n) { return n; }\nexport function buildApplyFailureIncident(r, e) { return { alertRaisedAt: r.nextRetryAt }; }\n`;
const SERVER_WIRED = "startActionsExecApplier({});\n";
const SERVER_S3 = "// no applier loop started\n";
const ANSWER = "actions-exec-ext:h1:1@2026-12-11T05:00:00Z";
const APPLIED_LEDGER = JSON.stringify({
  version: 1,
  records: [
    {
      answerId: ANSWER,
      ledgerId: "h1",
      handle: "h1",
      approve: true,
      answeredAt: "2026-12-11T05:00:00Z",
      state: "applied",
      updatedAt: "2026-12-11T05:00:01Z",
    },
  ],
});
const EMPTY_LEDGER = JSON.stringify({ version: 1, records: [] });

async function fixture(files: Record<string, string>) {
  const dir = await mkdtemp(join(tmpdir(), "verify-apply-"));
  for (const [name, body] of Object.entries(files)) await writeFile(join(dir, name), body);
  return {
    dir,
    args: (...extra: string[]) => [
      "--deployed-applier",
      join(dir, "applier.ts"),
      "--deployed-server",
      join(dir, "server.ts"),
      "--ledger-file",
      join(dir, "ledger.json"),
      "--answer-id",
      ANSWER,
      ...extra,
    ],
  };
}

async function run(args: string[]) {
  const proc = Bun.spawn(["bun", "run", SCRIPT, ...args], { stdout: "pipe", stderr: "pipe" });
  const [out, err] = await Promise.all([new Response(proc.stdout).text(), new Response(proc.stderr).text()]);
  return { code: await proc.exited, out, err };
}

const cleanups: string[] = [];
const mk = async (files: Record<string, string>) => {
  const f = await fixture(files);
  cleanups.push(f.dir);
  return f;
};
const base = { "applier.ts": APPLIER, "server.ts": SERVER_S3, "ledger.json": EMPTY_LEDGER };

describe("verify-actions-exec-apply argument contract (#3352)", () => {
  test("unknown flag is a usage error (exit 2) before any read", async () => {
    const f = await mk(base);
    const r = await run(["not-even-a-flag"]);
    expect(r.code).toBe(2);
    expect(r.err).toMatch(/unrecognised argument: not-even-a-flag/);
    expect(r.err).toContain("usage:");
    void f;
  });

  test("a valueless option is a usage error, never a default", async () => {
    const r = await run(["--deployed-applier"]);
    expect(r.code).toBe(2);
    expect(r.err).toMatch(/--deployed-applier requires a value/);
  });

  test("a duplicated option is a usage error", async () => {
    const f = await mk(base);
    const r = await run([...f.args(), "--answer-id", ANSWER]);
    expect(r.code).toBe(2);
    expect(r.err).toMatch(/--answer-id was given more than once/);
  });

  test("a missing required option is a usage error naming it", async () => {
    const r = await run(["--json"]);
    expect(r.code).toBe(2);
    expect(r.err).toMatch(/missing required argument: --deployed-applier/);
  });
});

describe("verify-actions-exec-apply verdicts", () => {
  test("today's S3-only deployment + empty ledger exits 3 naming both legs", async () => {
    const f = await mk(base);
    const r = await run(f.args("--json"));
    expect(r.code).toBe(3);
    const verdict = JSON.parse(r.out);
    expect(verdict.ready).toBe(false);
    expect(verdict.unmet).toEqual(["deployed-applier-s4", "ledger-applied"]);
    expect(verdict.deployed.status).toBe("s3-only-drift");
  });

  test("fresh S4 deployment with an applied row exits 0", async () => {
    const f = await mk({ "applier.ts": S4, "server.ts": SERVER_WIRED, "ledger.json": APPLIED_LEDGER });
    const r = await run(f.args());
    expect(r.code).toBe(0);
    expect(r.out).toMatch(/READY/);
  });

  test("an unreadable artifact is exit 2, not a fake verdict", async () => {
    const dir = await mkdtemp(join(tmpdir(), "verify-apply-"));
    cleanups.push(dir);
    await writeFile(join(dir, "server.ts"), SERVER_S3);
    await writeFile(join(dir, "ledger.json"), EMPTY_LEDGER);
    const r = await run([
      "--deployed-applier",
      join(dir, "missing.ts"),
      "--deployed-server",
      join(dir, "server.ts"),
      "--ledger-file",
      join(dir, "ledger.json"),
      "--answer-id",
      ANSWER,
    ]);
    expect(r.code).toBe(2);
    expect(r.err).toMatch(/cannot read deployed applier/);
  });

  test("an absent ledger is no-rows (exit 3), not a usage error", async () => {
    const f = await mk({ "applier.ts": S4, "server.ts": SERVER_WIRED });
    const r = await run(f.args("--json"));
    expect(r.code).toBe(3);
    const verdict = JSON.parse(r.out);
    expect(verdict.unmet).toEqual(["ledger-applied"]);
    expect(verdict.ledger.absent).toBe(true);
    expect(verdict.ledger.reason).toMatch(/no ledger file yet/);
  });

  test("a malformed ledger is exit 2", async () => {
    const f = await mk({ "applier.ts": S4, "server.ts": SERVER_WIRED, "ledger.json": "{not json" });
    const r = await run(f.args());
    expect(r.code).toBe(2);
    expect(r.err).toMatch(/invalid applier ledger JSON/);
  });
});

describe("cleanup", () => {
  test("remove fixtures", async () => {
    await Promise.all(cleanups.splice(0).map((d) => rm(d, { recursive: true, force: true })));
    expect(true).toBe(true);
  });
});
