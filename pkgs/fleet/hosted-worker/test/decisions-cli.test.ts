// Decisions CLI tests (#18224 + the decisions-store Cloudflare
// migration, 2026-12-10). Oracles: the operator contract (#3352)
// — the whole command line is declared, anything else is a usage
// error (exit 2) before any file, network or subprocess work —
// and the migration verbs' wire behaviour, exercised end to end:
// the CLI runs as a subprocess against a loopback HTTP server
// that dispatches to the real router over a fixture decisions
// store, with the door token passed by env exactly as the seat
// resolves it by name.

import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { sha256Hex, type AuthDeps } from "../src/auth.ts";
import { configFromEnv } from "../src/config.ts";
import { FixtureDecisionsStore, type StoredDecisionSet } from "../src/decisions-door.ts";
import { dispatch } from "../src/router.ts";
import { BINDING_A } from "./helpers.ts";

const execFileAsync = promisify(execFile);
const CLI = join(dirname(fileURLToPath(import.meta.url)), "..", "decisions-cli.ts");
const DOOR_TOKEN = "svc-token-for-decisions-cli-test-0123456789";
const LAPTOP_TOKEN = "fixture-page-token-for-cli-laptop-set-0001";
const DOOR_COPY_TOKEN = "fixture-page-token-for-cli-door-copy-0002";

async function serveDoor(
  store: FixtureDecisionsStore,
  opts?: { failFirst?: number },
): Promise<{ base: string; close: () => Promise<void>; seen: () => number }> {
  const fixture = JSON.stringify({
    service_tokens: [
      {
        sha256: await sha256Hex(DOOR_TOKEN),
        binding_id: BINDING_A,
        routes: ["decisions"],
        active: true,
        label: "decisions-cli-test",
      },
    ],
  });
  const deps: AuthDeps = { config: configFromEnv({ TENANCY_FIXTURE_JSON: fixture }), decisionsStore: store };
  let seen = 0;
  const server: Server = createServer((req, res) => {
    seen += 1;
    if (opts?.failFirst !== undefined && seen <= opts.failFirst) {
      // Transport-failure oracle (worker-route fix, 2026-12-11):
      // the connection dies without an HTTP answer, exactly like
      // a dropped egress attempt on the seat.
      req.socket.destroy();
      return;
    }
    void (async () => {
      const chunks: Buffer[] = [];
      for await (const chunk of req) chunks.push(chunk as Buffer);
      const body = Buffer.concat(chunks);
      const headers: Record<string, string> = {};
      for (const [name, value] of Object.entries(req.headers)) {
        if (typeof value === "string") headers[name] = value;
      }
      const request = new Request(`http://127.0.0.1${req.url ?? "/"}`, {
        method: req.method,
        headers,
        ...(body.length && req.method !== "GET" && req.method !== "HEAD" ? { body } : {}),
      });
      const response = await dispatch(request, deps);
      res.writeHead(response.status, Object.fromEntries(response.headers.entries()));
      res.end(Buffer.from(await response.arrayBuffer()));
    })();
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  if (!address || typeof address === "string") throw new Error("test server has no port");
  return {
    base: `http://127.0.0.1:${address.port}`,
    close: () => new Promise<void>((resolve) => server.close(() => resolve())),
    seen: () => seen,
  };
}

interface CliRun {
  code: number;
  stdout: string;
  stderr: string;
}

async function runCli(args: string[], env: Record<string, string>): Promise<CliRun> {
  try {
    const { stdout, stderr } = await execFileAsync(process.execPath, ["--experimental-transform-types", CLI, ...args], {
      env: { ...process.env, ...env },
      timeout: 60_000,
    });
    return { code: 0, stdout, stderr };
  } catch (e) {
    const err = e as { code?: number; stdout?: string; stderr?: string };
    return { code: err.code ?? -1, stdout: err.stdout ?? "", stderr: err.stderr ?? "" };
  }
}

function doorEnv(base: string): Record<string, string> {
  return { DECISIONS_DOOR_URL: base, DECISIONS_DOOR_TOKEN: DOOR_TOKEN };
}

function laptopRecord(setId: string): StoredDecisionSet {
  return {
    setId,
    title: "CLI imported set",
    token: LAPTOP_TOKEN,
    createdAt: "2026-11-13T09:00:00.000Z",
    source: "pm-aggregator",
    items: [
      {
        ledgerId: "cli-item",
        title: "CLI item",
        group: "Decisions",
        links: [],
        questions: [
          {
            qid: "cli-item#1",
            question: "Imported through the CLI?",
            options: [{ id: "yes", label: "Yes" }],
            resolution: {
              kind: "answered",
              optionId: "yes",
              optionLabel: "Yes",
              at: "2026-11-13T10:00:00.000Z",
              via: "decisions-page",
            },
          },
        ],
      },
    ],
  } as StoredDecisionSet;
}

function writeStoreFile(dir: string, name: string, value: unknown): string {
  const path = join(dir, name);
  writeFileSync(path, JSON.stringify(value));
  return path;
}

function jsonLines(stdout: string): Record<string, unknown>[] {
  return stdout
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.startsWith("{"))
    .map((l) => JSON.parse(l) as Record<string, unknown>);
}

test("usage errors exit 2 before any work", async () => {
  const env = doorEnv("http://127.0.0.1:1");
  for (const args of [
    [],
    ["bogus"],
    ["import"],
    ["import", "--store"],
    ["import", "--store", "x.json", "--bogus"],
    ["draft-put", "some-set"],
    ["draft-put"],
    ["list", "extra"],
    ["submit", "--payload", "x.json", "--route", "bogus"],
  ]) {
    const run = await runCli(args, env);
    assert.equal(run.code, 2, `${JSON.stringify(args)} -> exit ${run.code}: ${run.stderr}`);
    assert.match(run.stderr, /usage:/);
  }
});

test("import moves sets and drafts into the door, merges dual-held sets, and is idempotent", async () => {
  const store = new FixtureDecisionsStore();
  // The dual-held set: the door's live copy, no resolution yet.
  const doorCopy = laptopRecord("cli-dual-held");
  doorCopy.token = DOOR_COPY_TOKEN;
  doorCopy.createdAt = "2026-12-02T09:00:00.000Z";
  delete doorCopy.items[0]!.questions[0]!.resolution;
  await store.putSet(doorCopy);

  const dir = mkdtempSync(join(tmpdir(), "decisions-cli-import-"));
  const server = await serveDoor(store);
  try {
    const draft = { questions: { "cli-item#1": { optionId: "yes" } }, bulk: [], updatedAt: "2026-12-10T20:00:00.000Z" };
    const storePath = writeStoreFile(dir, "laptop-store.json", {
      sets: [laptopRecord("cli-fresh-set"), laptopRecord("cli-dual-held")],
      drafts: { "cli-fresh-set": draft },
    });

    const first = await runCli(["import", "--store", storePath], doorEnv(server.base));
    assert.equal(first.code, 0, first.stderr);
    const lines = jsonLines(first.stdout);
    assert.deepEqual(lines, [
      { setId: "cli-fresh-set", result: "imported" },
      { setId: "cli-dual-held", result: "merged", resolutionsCopied: 1, conflicts: 0 },
      { setId: "cli-fresh-set", result: "draft-imported" },
      { sets: 2, drafts: 1, imported: 1, exists: 0, merged: 1, conflicts: 0, errors: 0 },
    ]);

    // The door now holds the fresh set verbatim, the merged
    // resolution on the door's own copy, and the draft.
    assert.equal((await store.getSet("cli-fresh-set"))?.token, LAPTOP_TOKEN);
    const mergedSet = await store.getSet("cli-dual-held");
    assert.equal(mergedSet?.token, DOOR_COPY_TOKEN);
    assert.equal(mergedSet?.createdAt, "2026-12-02T09:00:00.000Z");
    assert.equal(mergedSet?.items[0]?.questions[0]?.resolution?.optionId, "yes");
    assert.deepEqual(await store.getDraft("cli-fresh-set"), draft);

    // A second run is all exists: nothing moves twice.
    const second = await runCli(["import", "--store", storePath], doorEnv(server.base));
    assert.equal(second.code, 0, second.stderr);
    const secondLines = jsonLines(second.stdout);
    assert.deepEqual(secondLines[secondLines.length - 1], {
      sets: 2,
      drafts: 1,
      imported: 0,
      exists: 2,
      merged: 0,
      conflicts: 0,
      errors: 0,
    });
  } finally {
    await server.close();
    rmSync(dir, { recursive: true, force: true });
  }
});

test("import --dry-run prints the plan and never contacts the door", async () => {
  const dir = mkdtempSync(join(tmpdir(), "decisions-cli-dry-"));
  try {
    const storePath = writeStoreFile(dir, "laptop-store.json", {
      sets: { "cli-fresh-set": laptopRecord("cli-fresh-set") },
      drafts: { "cli-fresh-set": { questions: {}, bulk: [], updatedAt: "2026-12-10T20:00:00.000Z" } },
    });
    // An unroutable door URL and no token: any door contact fails,
    // so a clean exit proves the dry run stayed local. The sets
    // map shape (not a list) is accepted too.
    const run = await runCli(["import", "--store", storePath, "--dry-run"], {
      DECISIONS_DOOR_URL: "http://127.0.0.1:1",
      DECISIONS_DOOR_TOKEN: "",
    });
    assert.equal(run.code, 0, run.stderr);
    assert.deepEqual(jsonLines(run.stdout), [
      { setId: "cli-fresh-set", result: "dry-run" },
      { setId: "cli-fresh-set", result: "dry-run" },
      { sets: 1, drafts: 1, imported: 0, exists: 0, merged: 0, conflicts: 0, errors: 0 },
    ]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

/** An oversized set: 50 items each carrying ~40 KB of question
 * context, ~2 MB serialized — over the 900,000-byte part cap,
 * so the import must split it (into 3 parts at this size). */
function bigRecord(setId: string): StoredDecisionSet {
  const filler = "x".repeat(40_000);
  return {
    setId,
    title: "CLI oversized set",
    token: LAPTOP_TOKEN,
    createdAt: "2026-11-13T09:00:00.000Z",
    source: "pm-aggregator",
    items: Array.from({ length: 50 }, (_, i) => ({
      ledgerId: `big-item-${i}`,
      title: `Big item ${i}`,
      group: "Decisions",
      links: [],
      questions: [
        {
          qid: `big-item-${i}#1`,
          question: `Big question ${i}?`,
          context: filler,
          options: [{ id: "yes", label: "Yes" }],
          resolution: {
            kind: "answered",
            optionId: "yes",
            optionLabel: "Yes",
            at: "2026-11-13T10:00:00.000Z",
            via: "decisions-page",
          },
        },
      ],
    })),
  } as unknown as StoredDecisionSet;
}

test("import splits an oversized set into parts and lands it complete", async () => {
  const record = bigRecord("cli-big-set");
  assert.ok(JSON.stringify(record).length > 1_800_000, "fixture must exceed two part caps");
  const store = new FixtureDecisionsStore();
  const dir = mkdtempSync(join(tmpdir(), "decisions-cli-big-"));
  const server = await serveDoor(store);
  try {
    const storePath = writeStoreFile(dir, "laptop-store.json", { sets: [record], drafts: {} });

    const first = await runCli(["import", "--store", storePath], doorEnv(server.base));
    assert.equal(first.code, 0, first.stderr);
    assert.deepEqual(jsonLines(first.stdout), [
      { setId: "cli-big-set", result: "imported", parts: 3 },
      { sets: 1, drafts: 0, imported: 1, exists: 0, merged: 0, conflicts: 0, errors: 0 },
    ]);

    // Landed complete and verbatim, with exactly one
    // set.imported event for the whole split import.
    const stored = await store.getSet("cli-big-set");
    assert.deepEqual(JSON.parse(JSON.stringify(stored)), JSON.parse(JSON.stringify(record)));
    assert.equal((await store.listEvents("cli-big-set")).filter((e) => e.kind === "set.imported").length, 1);

    // A second split run is all exists: no part appends twice.
    const second = await runCli(["import", "--store", storePath], doorEnv(server.base));
    assert.equal(second.code, 0, second.stderr);
    assert.deepEqual(jsonLines(second.stdout), [
      { setId: "cli-big-set", result: "exists", parts: 3 },
      { sets: 1, drafts: 0, imported: 0, exists: 1, merged: 0, conflicts: 0, errors: 0 },
    ]);
    assert.equal((await store.getSet("cli-big-set"))?.items.length, 50);
    assert.equal((await store.listEvents("cli-big-set")).filter((e) => e.kind === "set.imported").length, 1);
  } finally {
    await server.close();
    rmSync(dir, { recursive: true, force: true });
  }
});

test("import --dry-run reports the split plan (parts: n) without sending", async () => {
  const dir = mkdtempSync(join(tmpdir(), "decisions-cli-big-dry-"));
  try {
    const storePath = writeStoreFile(dir, "laptop-store.json", { sets: [bigRecord("cli-big-set")], drafts: {} });
    const run = await runCli(["import", "--store", storePath, "--dry-run"], {
      DECISIONS_DOOR_URL: "http://127.0.0.1:1",
      DECISIONS_DOOR_TOKEN: "",
    });
    assert.equal(run.code, 0, run.stderr);
    assert.deepEqual(jsonLines(run.stdout), [
      { setId: "cli-big-set", result: "dry-run", parts: 3 },
      { sets: 1, drafts: 0, imported: 0, exists: 0, merged: 0, conflicts: 0, errors: 0 },
    ]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("list, draft and draft-put read and write through the door", async () => {
  const store = new FixtureDecisionsStore();
  await store.putSet(laptopRecord("cli-fresh-set"));
  const dir = mkdtempSync(join(tmpdir(), "decisions-cli-verbs-"));
  const server = await serveDoor(store);
  try {
    const list = await runCli(["list"], doorEnv(server.base));
    assert.equal(list.code, 0, list.stderr);
    const index = JSON.parse(list.stdout) as { sets: { setId: string; resolved: number }[] };
    assert.deepEqual(index.sets, [
      {
        setId: "cli-fresh-set",
        title: "CLI imported set",
        createdAt: "2026-11-13T09:00:00.000Z",
        source: "pm-aggregator",
        items: 1,
        questions: 1,
        resolved: 1,
      },
    ]);
    assert.ok(!list.stdout.includes(LAPTOP_TOKEN), "list must not print a set token");

    const draft = {
      questions: {},
      bulk: [{ qid: "cli-item#1", kind: "deferred" }],
      updatedAt: "2026-12-10T21:00:00.000Z",
    };
    const payloadPath = writeStoreFile(dir, "draft.json", draft);
    const put = await runCli(["draft-put", "cli-fresh-set", "--payload", payloadPath], doorEnv(server.base));
    assert.equal(put.code, 0, put.stderr);
    assert.equal((JSON.parse(put.stdout) as { hasContent: boolean }).hasContent, true);

    const got = await runCli(["draft", "cli-fresh-set"], doorEnv(server.base));
    assert.equal(got.code, 0, got.stderr);
    assert.deepEqual((JSON.parse(got.stdout) as { draft: unknown }).draft, draft);
  } finally {
    await server.close();
    rmSync(dir, { recursive: true, force: true });
  }
});

test("door reads retry transport failures and succeed when the door answers", async () => {
  // Oracle (worker-route fix, 2026-12-11): the seat's egress
  // drops individual connection attempts while the door stays
  // healthy. A door that kills the first two connections without
  // an HTTP answer must still serve the read on the third
  // attempt — exit 0, the real index on stdout, exactly 3
  // requests seen server-side.
  const store = new FixtureDecisionsStore();
  await store.putSet(laptopRecord("cli-retry-set"));
  const server = await serveDoor(store, { failFirst: 2 });
  try {
    const list = await runCli(["list"], doorEnv(server.base));
    assert.equal(list.code, 0, list.stderr);
    const index = JSON.parse(list.stdout) as { sets: { setId: string }[] };
    assert.deepEqual(
      index.sets.map((s) => s.setId),
      ["cli-retry-set"],
    );
    assert.equal(server.seen(), 3);
  } finally {
    await server.close();
  }
});

test("door reads still fail when every attempt dies in transport", async () => {
  // Oracle: the retry is bounded — a door that kills every
  // connection yields exit 1 with "door unreachable" after
  // exactly 3 attempts, never an infinite loop or a fake answer.
  const store = new FixtureDecisionsStore();
  const server = await serveDoor(store, { failFirst: Number.MAX_SAFE_INTEGER });
  try {
    const list = await runCli(["list"], doorEnv(server.base));
    assert.equal(list.code, 1, list.stdout);
    assert.match(list.stderr, /door unreachable/);
    assert.equal(server.seen(), 3);
  } finally {
    await server.close();
  }
});
