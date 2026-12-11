#!/usr/bin/env bun
// Backfill views.json into the shared agg_views table before a
// later writer cutover. Dry-run is the default; the source file is
// retained. Command line: --views PATH [--apply], or standalone
// --help. Parse the complete command line before file reads or
// Turso network access.
import { readFile } from "node:fs/promises";
import { createTursoViewsRemote } from "../src/remote-stores.ts";
import { backfillViewsToRemote, parseViewsBackfillFile } from "../src/views-backfill.ts";

interface Args {
  views?: string;
  apply: boolean;
  help: boolean;
}

class UsageError extends Error {}

function parseArgs(argv: string[]): Args {
  if (argv.length === 1 && argv[0] === "--help") return { apply: false, help: true };
  const args: Args = { apply: false, help: false };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]!;
    if (arg === "--apply") {
      if (args.apply) throw new UsageError("--apply may be supplied only once");
      args.apply = true;
      continue;
    }
    if (arg === "--views" || arg.startsWith("--views=")) {
      if (args.views !== undefined) throw new UsageError("--views may be supplied only once");
      const value = arg === "--views" ? argv[++i] : arg.slice("--views=".length);
      if (!value || value.startsWith("-")) throw new UsageError("--views requires a path");
      args.views = value;
      continue;
    }
    throw new UsageError(`unexpected argument: ${arg}`);
  }
  if (!args.views) throw new UsageError("usage: backfill-views-to-turso.ts --views PATH [--apply]");
  return args;
}

async function main(): Promise<void> {
  let args: Args;
  try {
    args = parseArgs(process.argv.slice(2));
  } catch (error) {
    console.error(`backfill-views-to-turso: ${error instanceof Error ? error.message : String(error)}`);
    process.exitCode = 2;
    return;
  }
  if (args.help) {
    console.log("usage: backfill-views-to-turso.ts --views PATH [--apply]");
    return;
  }

  const envelope: unknown = JSON.parse(await readFile(args.views!, "utf8"));
  const source = parseViewsBackfillFile(envelope);
  const report = await backfillViewsToRemote(source, createTursoViewsRemote(), args.apply);
  console.log(JSON.stringify(report, null, 2));
  if (report.conflictingKeys.length > 0) process.exitCode = 3;
}

main().catch((error: unknown) => {
  console.error(`backfill-views-to-turso: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
});
