#!/usr/bin/env bun
// Backfill coverage-snapshot.json into the shared agg_coverage_*
// tables before a later writer cutover. Dry-run is the default; the
// source file is retained. Command line: --coverage PATH [--apply],
// or standalone --help. Parse the complete command line before file
// reads or Turso network access.
import { readFile } from "node:fs/promises";
import { createTursoCoverageRemote } from "../src/remote-stores.ts";
import { backfillCoverageToRemote, parseCoverageBackfillFile } from "../src/coverage-backfill.ts";

interface Args {
  coverage?: string;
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
    if (arg === "--coverage" || arg.startsWith("--coverage=")) {
      if (args.coverage !== undefined) throw new UsageError("--coverage may be supplied only once");
      const value = arg === "--coverage" ? argv[++i] : arg.slice("--coverage=".length);
      if (!value || value.startsWith("-")) throw new UsageError("--coverage requires a path");
      args.coverage = value;
      continue;
    }
    throw new UsageError(`unexpected argument: ${arg}`);
  }
  if (!args.coverage) throw new UsageError("usage: backfill-coverage-to-turso.ts --coverage PATH [--apply]");
  return args;
}

async function main(): Promise<void> {
  let args: Args;
  try {
    args = parseArgs(process.argv.slice(2));
  } catch (error) {
    console.error(`backfill-coverage-to-turso: ${error instanceof Error ? error.message : String(error)}`);
    process.exitCode = 2;
    return;
  }
  if (args.help) {
    console.log("usage: backfill-coverage-to-turso.ts --coverage PATH [--apply]");
    return;
  }

  const envelope: unknown = JSON.parse(await readFile(args.coverage!, "utf8"));
  const source = parseCoverageBackfillFile(envelope);
  const report = await backfillCoverageToRemote(source, createTursoCoverageRemote(), args.apply);
  console.log(JSON.stringify(report, null, 2));
  if (report.conflictingSlots.length > 0 || report.conflictingRepoKeys.length > 0) process.exitCode = 3;
}

main().catch((error: unknown) => {
  console.error(`backfill-coverage-to-turso: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
});
