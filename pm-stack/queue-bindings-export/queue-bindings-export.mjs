#!/usr/bin/env node
// queue-bindings-export — fleet-queue bindings + pool producer (#18127,
// follow-on of #4825; the queue-side half of production rollup
// ingestion).
//
// The spend pipeline's attribution step (pm-stack/aggregator/src/
// spend-attribution.ts) consumes two queue-owned inputs — session →
// task → issue bindings (SpendLaneBinding[]) and the project pool
// (ProjectPoolItem[]) — but the aggregator must never read the queue's
// own store: queue data stays behind its owner's exporter, exactly as
// OpenCode session data stays behind opencode-usage-export. This
// exporter is that owner-side producer, in the usage exporter's shape:
// a read-only pull over a queue source dump, emitting versioned JSON
// documents with a coverage block, atomically, on a timer.
//
// Inputs are source dumps produced on the queue host by the queue's
// own tooling (see README.md): a bindings dump and a pool dump, each
// JSON of the form { "complete": bool, "rows"|"items": [...] }. The
// exporter certifies a window only as far as its source does:
//
// - coverage.ok is true ONLY when the source dump asserts it is
//   complete (every row for the window, no truncation). A partial or
//   unasserted dump still exports — with coverage.ok false — so the
//   aggregator's ingestion maps it to sourceStatus != "ok" and
//   suppresses rollups instead of fabricating them (#4825 core rule).
// - A missing/unreadable/invalid source writes a FAILURE document and
//   exits non-zero; a failed tick can never look like a reading.
// - Conflicting duplicates are a hard failure, never a silent pick:
//   one session bound to two different issues, or one pool ref with
//   two different identities, means the source disagrees with itself.
//
// Outputs (default ~/atlas/queue-bindings-export/):
//   latest.json       bindings document (kind queue-bindings-export/v1)
//   pool-latest.json  pool document (kind queue-pool-export/v1)
//   history.jsonl     one line per tick, success or failure
import { appendFile, mkdir, readFile, rename, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

export const BINDINGS_KIND = "queue-bindings-export/v1";
export const POOL_KIND = "queue-pool-export/v1";
export const SOURCE = "file-export/queue-bindings-laptop";
export const DEFAULT_WINDOW_HOURS = 200;

export class ExportError extends Error {
  constructor(status, exitCode, detail) {
    super(detail);
    this.status = status;
    this.exitCode = exitCode;
  }
}

function requireString(v, field) {
  if (typeof v !== "string" || v.length === 0) throw new ExportError("invalid-source", 7, `${field}: expected a non-empty string`);
  return v;
}

/** Normalize one bindings-dump row to a SpendLaneBinding. Accepts the
 * camelCase shape and the queue's snake_case row shape
 * ({ session_id, task_id, repo + issue_number }). */
export function normalizeBinding(row, index) {
  const field = `bindings row ${index}`;
  if (typeof row !== "object" || row === null) throw new ExportError("invalid-source", 7, `${field}: not an object`);
  const sessionId = requireString(row.sessionId ?? row.session_id, `${field}.sessionId`);
  const taskId = requireString(row.taskId ?? row.task_id, `${field}.taskId`);
  let issueRef = row.issueRef ?? row.issue_ref;
  if (issueRef === undefined && typeof row.repo === "string" && Number.isFinite(row.issue_number)) {
    issueRef = `${row.repo}#${row.issue_number}`;
  }
  issueRef = requireString(issueRef, `${field}.issueRef`);
  if (!/^[^#\s]+\/[^#\s]+#\d+$/.test(issueRef)) throw new ExportError("invalid-source", 7, `${field}.issueRef: not an owner/repo#number ref: ${issueRef}`);
  return { sessionId, taskId, issueRef };
}

/** Dedupe bindings; identical rows collapse, conflicting rows fail. */
export function dedupeBindings(rows) {
  const bySession = new Map();
  for (const [i, row] of rows.entries()) {
    const binding = normalizeBinding(row, i);
    const prev = bySession.get(binding.sessionId);
    if (prev && (prev.taskId !== binding.taskId || prev.issueRef !== binding.issueRef)) {
      throw new ExportError(
        "invalid-source",
        7,
        `bindings: session ${binding.sessionId} is bound to both ${prev.issueRef} (task ${prev.taskId}) and ${binding.issueRef} (task ${binding.taskId})`,
      );
    }
    bySession.set(binding.sessionId, binding);
  }
  return [...bySession.values()].sort((a, b) => a.sessionId.localeCompare(b.sessionId));
}

/** Validate pool items; identical refs collapse, conflicting fail. */
export function dedupePoolItems(items) {
  const byRef = new Map();
  for (const [i, item] of items.entries()) {
    const field = `pool item ${i}`;
    if (typeof item !== "object" || item === null) throw new ExportError("invalid-source", 7, `${field}: not an object`);
    const ref = requireString(item.ref, `${field}.ref`);
    if (!/^[^#\s]+\/[^#\s]+#\d+$/.test(ref)) throw new ExportError("invalid-source", 7, `${field}.ref: not an owner/repo#number ref: ${ref}`);
    if (!Number.isFinite(item.number)) throw new ExportError("invalid-source", 7, `${field}.number: expected a finite number`);
    requireString(item.contentKind, `${field}.contentKind`);
    const prev = byRef.get(ref);
    if (prev && (prev.number !== item.number || prev.contentKind !== item.contentKind)) {
      throw new ExportError("invalid-source", 7, `pool: ref ${ref} appears with conflicting number/contentKind`);
    }
    byRef.set(ref, item);
  }
  return [...byRef.values()].sort((a, b) => a.ref.localeCompare(b.ref));
}

function coverageBlock({ windowStart, windowEnd, sourceComplete }) {
  // The producer certifies exactly what its source certified: the
  // stated window, whole, only when the dump asserted completeness.
  return { windowStart, windowEnd, ok: sourceComplete === true };
}

export function buildBindingsDocument({ measuredAt, windowStart, windowEnd, sourceComplete, rows }) {
  return {
    kind: BINDINGS_KIND,
    version: 1,
    service: "fleet-queue",
    source: SOURCE,
    status: "ok",
    measuredAt,
    coverage: coverageBlock({ windowStart, windowEnd, sourceComplete }),
    bindings: dedupeBindings(rows),
  };
}

export function buildPoolDocument({ measuredAt, windowStart, windowEnd, sourceComplete, items }) {
  return {
    kind: POOL_KIND,
    version: 1,
    service: "fleet-queue",
    source: SOURCE,
    status: "ok",
    measuredAt,
    coverage: coverageBlock({ windowStart, windowEnd, sourceComplete }),
    items: dedupePoolItems(items),
  };
}

export function failureDocument(status, detail, attemptedAt) {
  return { service: "fleet-queue", source: SOURCE, status, attemptedAt, detail };
}

async function readSourceDump(path, label) {
  let text;
  try {
    text = await readFile(path, "utf8");
  } catch (e) {
    if (e && e.code === "ENOENT") throw new ExportError("source-missing", 3, `${label}: source dump missing at ${path}`);
    throw new ExportError("read-failed", 6, `${label}: source dump unreadable at ${path}: ${e instanceof Error ? e.message : String(e)}`);
  }
  let doc;
  try {
    doc = JSON.parse(text);
  } catch {
    throw new ExportError("invalid-source", 7, `${label}: source dump at ${path} is not valid JSON`);
  }
  if (typeof doc !== "object" || doc === null) throw new ExportError("invalid-source", 7, `${label}: source dump is not an object`);
  return doc;
}

async function writeAtomic(path, doc) {
  const tmp = `${path}.tmp-${process.pid}`;
  await writeFile(tmp, JSON.stringify(doc, null, 2) + "\n", "utf8");
  await rename(tmp, path);
}

export function parseArgs(argv) {
  const args = { bindingsSource: null, poolSource: null, outDir: null, windowHours: DEFAULT_WINDOW_HOURS };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--bindings-source") args.bindingsSource = argv[++i];
    else if (a === "--pool-source") args.poolSource = argv[++i];
    else if (a === "--out-dir") args.outDir = argv[++i];
    else if (a === "--window-hours") {
      args.windowHours = Number(argv[++i]);
      if (!Number.isFinite(args.windowHours) || args.windowHours <= 0)
        throw new ExportError("invalid-args", 2, `--window-hours: expected a positive number`);
    } else throw new ExportError("invalid-args", 2, `unknown argument: ${a}`);
  }
  if (!args.bindingsSource) throw new ExportError("invalid-args", 2, "--bindings-source is required");
  if (!args.poolSource) throw new ExportError("invalid-args", 2, "--pool-source is required");
  if (!args.outDir) args.outDir = join(homedir(), "atlas", "queue-bindings-export");
  return args;
}

/** One exporter tick. Returns { exitCode, doc } — main() is a thin
 * shell over this so tests drive the whole tick offline. */
export async function run(argv, now = new Date()) {
  const args = parseArgs(argv);
  const attemptedAt = now.toISOString();
  await mkdir(args.outDir, { recursive: true });
  const historyPath = join(args.outDir, "history.jsonl");
  try {
    const bindingsDump = await readSourceDump(args.bindingsSource, "bindings");
    const poolDump = await readSourceDump(args.poolSource, "pool");
    const bindingRows = bindingsDump.bindings ?? bindingsDump.rows;
    if (!Array.isArray(bindingRows)) throw new ExportError("invalid-source", 7, "bindings: source dump has no bindings/rows array");
    if (!Array.isArray(poolDump.items)) throw new ExportError("invalid-source", 7, "pool: source dump has no items array");
    const windowEnd = attemptedAt;
    const windowStart = new Date(now.getTime() - args.windowHours * 3_600_000).toISOString();
    const bindings = buildBindingsDocument({
      measuredAt: attemptedAt,
      windowStart,
      windowEnd,
      sourceComplete: bindingsDump.complete === true,
      rows: bindingRows,
    });
    const pool = buildPoolDocument({
      measuredAt: attemptedAt,
      windowStart,
      windowEnd,
      sourceComplete: poolDump.complete === true,
      items: poolDump.items,
    });
    await writeAtomic(join(args.outDir, "latest.json"), bindings);
    await writeAtomic(join(args.outDir, "pool-latest.json"), pool);
    await appendFile(historyPath, JSON.stringify({ status: "ok", measuredAt: attemptedAt, bindings: bindings.bindings.length, poolItems: pool.items.length }) + "\n", "utf8");
    return { exitCode: 0, doc: bindings, pool };
  } catch (e) {
    const err = e instanceof ExportError ? e : new ExportError("read-failed", 6, e instanceof Error ? e.message : String(e));
    const doc = failureDocument(err.status, err.message, attemptedAt);
    await writeAtomic(join(args.outDir, "latest.json"), doc).catch(() => {});
    await appendFile(historyPath, JSON.stringify(doc) + "\n", "utf8").catch(() => {});
    return { exitCode: err.exitCode, doc };
  }
}

export async function main(argv = process.argv.slice(2)) {
  try {
    const { exitCode, doc } = await run(argv);
    console.log(JSON.stringify({ status: doc.status, exitCode }));
    return exitCode;
  } catch (e) {
    const err = e instanceof ExportError ? e : new ExportError("read-failed", 6, e instanceof Error ? e.message : String(e));
    console.error(`queue-bindings-export: ${err.status}: ${err.message}`);
    return err.exitCode;
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  process.exitCode = await main();
}
