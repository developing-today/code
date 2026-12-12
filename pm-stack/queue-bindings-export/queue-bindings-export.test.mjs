// queue-bindings-export (#18127): offline tests over fixture source
// dumps. Oracles: the emitted documents carry the versioned kind and
// a coverage block whose ok is true ONLY when the source dump
// asserted completeness; conflicting duplicate bindings/pool refs are
// a hard failure (never a silent pick); a missing source produces a
// failure document and a non-zero exit, never a reading.
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import {
  buildBindingsDocument,
  buildPoolDocument,
  dedupeBindings,
  normalizeBinding,
  run,
} from "./queue-bindings-export.mjs";

const WINDOW = { windowStart: "2026-11-29T00:00:00Z", windowEnd: "2026-12-08T03:00:00Z", measuredAt: "2026-12-08T03:00:00Z" };

test("normalizeBinding accepts camelCase and the queue's snake_case rows", () => {
  assert.deepEqual(normalizeBinding({ sessionId: "s1", taskId: "t1", issueRef: "developing-today/code#18127" }, 0), {
    sessionId: "s1",
    taskId: "t1",
    issueRef: "developing-today/code#18127",
  });
  assert.deepEqual(normalizeBinding({ session_id: "s2", task_id: "t2", repo: "developing-today/code", issue_number: 4825 }, 1), {
    sessionId: "s2",
    taskId: "t2",
    issueRef: "developing-today/code#4825",
  });
});

test("dedupeBindings collapses identical rows and rejects conflicts", () => {
  const rows = [
    { sessionId: "s1", taskId: "t1", issueRef: "developing-today/code#1" },
    { sessionId: "s1", taskId: "t1", issueRef: "developing-today/code#1" },
  ];
  assert.equal(dedupeBindings(rows).length, 1);
  assert.throws(
    () => dedupeBindings([...rows, { sessionId: "s1", taskId: "t9", issueRef: "developing-today/code#2" }]),
    /bound to both/,
  );
});

test("coverage.ok mirrors the source's completeness assertion exactly", () => {
  const complete = buildBindingsDocument({ ...WINDOW, sourceComplete: true, rows: [] });
  assert.equal(complete.kind, "queue-bindings-export/v1");
  assert.equal(complete.coverage.ok, true);
  const partial = buildBindingsDocument({ ...WINDOW, sourceComplete: false, rows: [] });
  assert.equal(partial.coverage.ok, false);
  const unasserted = buildPoolDocument({ ...WINDOW, sourceComplete: undefined, items: [] });
  assert.equal(unasserted.kind, "queue-pool-export/v1");
  assert.equal(unasserted.coverage.ok, false);
});

async function fixtureDump(dir, name, doc) {
  const path = join(dir, name);
  await writeFile(path, JSON.stringify(doc), "utf8");
  return path;
}

test("run: complete dumps write both documents and exit 0", async () => {
  const dir = await mkdtemp(join(tmpdir(), "queue-bindings-export-"));
  try {
    const outDir = join(dir, "out");
    const bindingsSource = await fixtureDump(dir, "bindings.json", {
      complete: true,
      rows: [{ session_id: "ses_1", task_id: "task-1", repo: "developing-today/code", issue_number: 18127 }],
    });
    const poolSource = await fixtureDump(dir, "pool.json", {
      complete: true,
      items: [{ ref: "developing-today/code#18127", number: 18127, contentKind: "issue" }],
    });
    const { exitCode, doc, pool } = await run(
      ["--bindings-source", bindingsSource, "--pool-source", poolSource, "--out-dir", outDir, "--window-hours", "200"],
      new Date("2026-12-08T03:00:00Z"),
    );
    assert.equal(exitCode, 0);
    assert.equal(doc.coverage.ok, true);
    assert.deepEqual(doc.bindings, [{ sessionId: "ses_1", taskId: "task-1", issueRef: "developing-today/code#18127" }]);
    assert.equal(pool.items.length, 1);
    const onDisk = JSON.parse(await readFile(join(outDir, "latest.json"), "utf8"));
    assert.equal(onDisk.kind, "queue-bindings-export/v1");
    const poolOnDisk = JSON.parse(await readFile(join(outDir, "pool-latest.json"), "utf8"));
    assert.equal(poolOnDisk.kind, "queue-pool-export/v1");
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

test("run: an incomplete dump still exports, with coverage.ok false", async () => {
  const dir = await mkdtemp(join(tmpdir(), "queue-bindings-export-"));
  try {
    const outDir = join(dir, "out");
    const bindingsSource = await fixtureDump(dir, "bindings.json", { complete: false, rows: [] });
    const poolSource = await fixtureDump(dir, "pool.json", { complete: true, items: [] });
    const { exitCode, doc } = await run(
      ["--bindings-source", bindingsSource, "--pool-source", poolSource, "--out-dir", outDir],
      new Date("2026-12-08T03:00:00Z"),
    );
    assert.equal(exitCode, 0);
    assert.equal(doc.status, "ok");
    assert.equal(doc.coverage.ok, false);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

test("run: a missing source writes a failure document and exits non-zero", async () => {
  const dir = await mkdtemp(join(tmpdir(), "queue-bindings-export-"));
  try {
    const outDir = join(dir, "out");
    const poolSource = await fixtureDump(dir, "pool.json", { complete: true, items: [] });
    const { exitCode, doc } = await run(
      ["--bindings-source", join(dir, "nope.json"), "--pool-source", poolSource, "--out-dir", outDir],
      new Date("2026-12-08T03:00:00Z"),
    );
    assert.equal(exitCode, 3);
    assert.equal(doc.status, "source-missing");
    assert.equal(doc.bindings, undefined);
    const onDisk = JSON.parse(await readFile(join(outDir, "latest.json"), "utf8"));
    assert.equal(onDisk.status, "source-missing");
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
