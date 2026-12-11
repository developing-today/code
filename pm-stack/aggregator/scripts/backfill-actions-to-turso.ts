#!/usr/bin/env bun
// Backfill file-backed dashboard actions into agg_actions before changing
// PM_AGG_STORE_BACKEND. Dry-run is the default; the source file is retained.
// Command line: --actions PATH [--apply], or standalone --help. Parse the
// complete command line before file reads or Turso network access.
import { readFile } from "node:fs/promises";
import { createTursoActionsRemote } from "../src/remote-stores.ts";
import { backfillActionsToRemote, parseActionsBackfillFile } from "../src/actions-backfill.ts";

interface Args {
  actions?: string;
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
    if (arg === "--actions" || arg.startsWith("--actions=")) {
      if (args.actions !== undefined) throw new UsageError("--actions may be supplied only once");
      const value = arg === "--actions" ? argv[++i] : arg.slice("--actions=".length);
      if (!value || value.startsWith("-")) throw new UsageError("--actions requires a path");
      args.actions = value;
      continue;
    }
    throw new UsageError(`unexpected argument: ${arg}`);
  }
  if (!args.actions) throw new UsageError("usage: backfill-actions-to-turso.ts --actions PATH [--apply]");
  return args;
}

async function main(): Promise<void> {
  let args: Args;
  try {
    args = parseArgs(process.argv.slice(2));
  } catch (error) {
    console.error(`backfill-actions-to-turso: ${error instanceof Error ? error.message : String(error)}`);
    process.exitCode = 2;
    return;
  }
  if (args.help) {
    console.log("usage: backfill-actions-to-turso.ts --actions PATH [--apply]");
    return;
  }

  const envelope: unknown = JSON.parse(await readFile(args.actions!, "utf8"));
  const source = parseActionsBackfillFile(envelope);
  const report = await backfillActionsToRemote(source, createTursoActionsRemote(), args.apply);
  console.log(JSON.stringify(report, null, 2));
  if (report.conflictingIds.length > 0) process.exitCode = 3;
}

main().catch((error: unknown) => {
  console.error(`backfill-actions-to-turso: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
});
