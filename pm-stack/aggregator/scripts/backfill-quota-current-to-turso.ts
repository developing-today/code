#!/usr/bin/env bun
// Backfill the quota gatherer's quota-current.json into the shared
// agg_quota_current_* tables before a later writer cutover. Dry-run is
// the default; the source file is retained. Command line:
// --quota-current PATH [--apply], or standalone --help. Parse the
// complete command line before file reads or Turso network access.
import { readFile } from "node:fs/promises";
import { createTursoQuotaCurrentRemote } from "../src/remote-stores.ts";
import { backfillQuotaCurrentToRemote, parseQuotaCurrentBackfillFile } from "../src/quota-current-backfill.ts";

interface Args {
  quotaCurrent?: string;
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
    if (arg === "--quota-current" || arg.startsWith("--quota-current=")) {
      if (args.quotaCurrent !== undefined) throw new UsageError("--quota-current may be supplied only once");
      const value = arg === "--quota-current" ? argv[++i] : arg.slice("--quota-current=".length);
      if (!value || value.startsWith("-")) throw new UsageError("--quota-current requires a path");
      args.quotaCurrent = value;
      continue;
    }
    throw new UsageError(`unexpected argument: ${arg}`);
  }
  if (!args.quotaCurrent)
    throw new UsageError("usage: backfill-quota-current-to-turso.ts --quota-current PATH [--apply]");
  return args;
}

async function main(): Promise<void> {
  let args: Args;
  try {
    args = parseArgs(process.argv.slice(2));
  } catch (error) {
    console.error(`backfill-quota-current-to-turso: ${error instanceof Error ? error.message : String(error)}`);
    process.exitCode = 2;
    return;
  }
  if (args.help) {
    console.log("usage: backfill-quota-current-to-turso.ts --quota-current PATH [--apply]");
    return;
  }

  const envelope: unknown = JSON.parse(await readFile(args.quotaCurrent!, "utf8"));
  const source = parseQuotaCurrentBackfillFile(envelope);
  const report = await backfillQuotaCurrentToRemote(source, createTursoQuotaCurrentRemote(), args.apply);
  console.log(JSON.stringify(report, null, 2));
  if (report.conflictingKeys.length > 0 || report.conflictingWindowKeys.length > 0) process.exitCode = 3;
}

main().catch((error: unknown) => {
  console.error(`backfill-quota-current-to-turso: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
});
