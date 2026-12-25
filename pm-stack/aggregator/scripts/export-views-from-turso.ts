#!/usr/bin/env bun
// Restore the canonical agg_views rows to a JSON file before switching
// PM_AGG_STORE_BACKEND back to file. Dry-run is the default. Command
// line: --output PATH [--apply] [--replace]; parse the entire contract
// before resolving the remote client or writing any file.
import { randomBytes } from "node:crypto";
import { link, mkdir, readFile, rename, unlink, writeFile } from "node:fs/promises";
import { dirname } from "node:path";
import { createTursoViewsRemote } from "../src/remote-stores.ts";
import { canonicalJson, parseViewsBackfillFile, readViewsForRestore } from "../src/views-backfill.ts";

interface Args {
  output?: string;
  apply: boolean;
  replace: boolean;
  help: boolean;
}

class UsageError extends Error {}

function parseArgs(argv: string[]): Args {
  if (argv.length === 1 && argv[0] === "--help") {
    return { apply: false, replace: false, help: true };
  }
  const args: Args = { apply: false, replace: false, help: false };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]!;
    if (arg === "--apply") {
      if (args.apply) throw new UsageError("--apply may be supplied only once");
      args.apply = true;
      continue;
    }
    if (arg === "--replace") {
      if (args.replace) throw new UsageError("--replace may be supplied only once");
      args.replace = true;
      continue;
    }
    if (arg === "--output" || arg.startsWith("--output=")) {
      if (args.output !== undefined) throw new UsageError("--output may be supplied only once");
      const value = arg === "--output" ? argv[++i] : arg.slice("--output=".length);
      if (!value || value.startsWith("-")) throw new UsageError("--output requires a path");
      args.output = value;
      continue;
    }
    throw new UsageError(`unexpected argument: ${arg}`);
  }
  if (!args.output) throw new UsageError("usage: export-views-from-turso.ts --output PATH [--apply] [--replace]");
  if (args.replace && !args.apply) throw new UsageError("--replace requires --apply");
  return args;
}

async function writeAtomically(path: string, data: string, replace: boolean): Promise<void> {
  await mkdir(dirname(path), { recursive: true });
  const temp = `${path}.tmp-${process.pid}-${randomBytes(6).toString("hex")}`;
  await writeFile(temp, data, { flag: "wx", mode: 0o600 });
  try {
    if (replace) await rename(temp, path);
    else {
      await link(temp, path);
      await unlink(temp);
    }
  } catch (error) {
    await unlink(temp).catch(() => {});
    throw error;
  }
}

async function main(): Promise<void> {
  let args: Args;
  try {
    args = parseArgs(process.argv.slice(2));
  } catch (error) {
    console.error(`export-views-from-turso: ${error instanceof Error ? error.message : String(error)}`);
    process.exitCode = 2;
    return;
  }
  if (args.help) {
    console.log("usage: export-views-from-turso.ts --output PATH [--apply] [--replace]");
    return;
  }

  const envelope = await readViewsForRestore(createTursoViewsRemote());
  if (args.apply) {
    await writeAtomically(args.output!, `${JSON.stringify(envelope, null, 2)}\n`, args.replace);
    const restored = parseViewsBackfillFile(JSON.parse(await readFile(args.output!, "utf8")));
    if (canonicalJson(restored) !== canonicalJson(envelope.views)) {
      throw new Error("restored views file did not match the validated Turso export");
    }
  }
  console.log(
    JSON.stringify({ mode: args.apply ? "apply" : "dry-run", output: args.output, views: envelope.views.length }),
  );
}

main().catch((error: unknown) => {
  console.error(`export-views-from-turso: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
});
