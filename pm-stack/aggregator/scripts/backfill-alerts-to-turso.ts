#!/usr/bin/env bun
// Backfill an alerts export into the shared agg_alerts_* tables
// before a later writer cutover. Dry-run is the default; the source
// file is retained. Command line: --alerts PATH [--apply], or
// standalone --help. Parse the complete command line before file
// reads or Turso network access.
import { readFile } from "node:fs/promises";
import { createTursoAlertsRemote } from "../src/remote-stores.ts";
import { backfillAlertsToRemote, parseAlertsBackfillFile } from "../src/alerts-backfill.ts";

interface Args {
  alerts?: string;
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
    if (arg === "--alerts" || arg.startsWith("--alerts=")) {
      if (args.alerts !== undefined) throw new UsageError("--alerts may be supplied only once");
      const value = arg === "--alerts" ? argv[++i] : arg.slice("--alerts=".length);
      if (!value || value.startsWith("-")) throw new UsageError("--alerts requires a path");
      args.alerts = value;
      continue;
    }
    throw new UsageError(`unexpected argument: ${arg}`);
  }
  if (!args.alerts) throw new UsageError("usage: backfill-alerts-to-turso.ts --alerts PATH [--apply]");
  return args;
}

async function main(): Promise<void> {
  let args: Args;
  try {
    args = parseArgs(process.argv.slice(2));
  } catch (error) {
    console.error(`backfill-alerts-to-turso: ${error instanceof Error ? error.message : String(error)}`);
    process.exitCode = 2;
    return;
  }
  if (args.help) {
    console.log("usage: backfill-alerts-to-turso.ts --alerts PATH [--apply]");
    return;
  }

  const envelope: unknown = JSON.parse(await readFile(args.alerts!, "utf8"));
  const source = parseAlertsBackfillFile(envelope);
  const report = await backfillAlertsToRemote(source, createTursoAlertsRemote(), args.apply);
  console.log(JSON.stringify(report, null, 2));
  if (report.conflictingKeys.length > 0) process.exitCode = 3;
}

main().catch((error: unknown) => {
  console.error(`backfill-alerts-to-turso: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
});
