#!/usr/bin/env bun
// Restore an exported agg_alerts_* envelope into legacy alerts.* tables
// before switching PM_AGG_ALERTS_BACKEND back to legacy. Dry-run is the
// default. Apply merges idempotently and refuses conflicts; --replace
// explicitly clears the paused legacy ledger before restoring the shared
// snapshot. Parse the complete CLI contract before file or remote access.
import { readFile } from "node:fs/promises";
import { createLegacyAlertsRemote } from "../src/remote-stores.ts";
import { backfillAlertsToRemote, parseAlertsBackfillFile } from "../src/alerts-backfill.ts";

interface Args {
  alerts?: string;
  apply: boolean;
  replace: boolean;
  help: boolean;
}

class UsageError extends Error {}

export function parseArgs(argv: string[]): Args {
  if (argv.length === 1 && argv[0] === "--help") return { apply: false, replace: false, help: true };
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
    if (arg === "--alerts" || arg.startsWith("--alerts=")) {
      if (args.alerts !== undefined) throw new UsageError("--alerts may be supplied only once");
      const value = arg === "--alerts" ? argv[++i] : arg.slice("--alerts=".length);
      if (!value || value.startsWith("-")) throw new UsageError("--alerts requires a path");
      args.alerts = value;
      continue;
    }
    throw new UsageError(`unexpected argument: ${arg}`);
  }
  if (!args.alerts) throw new UsageError("usage: backfill-alerts-from-turso.ts --alerts PATH [--apply [--replace]]");
  if (args.replace && !args.apply) throw new UsageError("--replace requires --apply");
  return args;
}

async function main(argv = process.argv.slice(2)): Promise<number> {
  let args: Args;
  try {
    args = parseArgs(argv);
  } catch (error) {
    console.error(`backfill-alerts-from-turso: ${error instanceof Error ? error.message : String(error)}`);
    return 2;
  }
  if (args.help) {
    console.log("usage: backfill-alerts-from-turso.ts --alerts PATH [--apply [--replace]]");
    return 0;
  }

  const envelope: unknown = JSON.parse(await readFile(args.alerts!, "utf8"));
  const source = parseAlertsBackfillFile(envelope);
  const remote = createLegacyAlertsRemote();
  if (args.apply && args.replace) await remote.clearAll();
  const report = await backfillAlertsToRemote(source, remote, args.apply);
  console.log(JSON.stringify(report, null, 2));
  if (report.conflictingKeys.length > 0) return 3;
  return 0;
}

if (import.meta.main) {
  main()
    .then((code) => {
      process.exitCode = code;
    })
    .catch((error: unknown) => {
      console.error(`backfill-alerts-from-turso: ${error instanceof Error ? error.message : String(error)}`);
      process.exitCode = 1;
    });
}
