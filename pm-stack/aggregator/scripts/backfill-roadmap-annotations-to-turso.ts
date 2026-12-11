#!/usr/bin/env bun
// Backfill roadmap-annotations.json into the shared Move 1 tables before a
// later writer cutover. Dry-run is the default and the source is retained.
// Command line: --annotations PATH [--apply], or standalone --help. Parse the
// complete command line before file reads or Turso network access.
import { readFile } from "node:fs/promises";
import { createTursoRoadmapAnnotationsRemote } from "../src/remote-stores.ts";
import {
  backfillRoadmapAnnotationsToRemote,
  parseRoadmapAnnotationsBackfillFile,
} from "../src/roadmap-annotations-backfill.ts";

interface Args {
  annotations?: string;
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
    if (arg === "--annotations" || arg.startsWith("--annotations=")) {
      if (args.annotations !== undefined) throw new UsageError("--annotations may be supplied only once");
      const value = arg === "--annotations" ? argv[++i] : arg.slice("--annotations=".length);
      if (!value || value.startsWith("-")) throw new UsageError("--annotations requires a path");
      args.annotations = value;
      continue;
    }
    throw new UsageError(`unexpected argument: ${arg}`);
  }
  if (!args.annotations)
    throw new UsageError("usage: backfill-roadmap-annotations-to-turso.ts --annotations PATH [--apply]");
  return args;
}

async function main(): Promise<void> {
  let args: Args;
  try {
    args = parseArgs(process.argv.slice(2));
  } catch (error) {
    console.error(`backfill-roadmap-annotations-to-turso: ${error instanceof Error ? error.message : String(error)}`);
    process.exitCode = 2;
    return;
  }
  if (args.help) {
    console.log("usage: backfill-roadmap-annotations-to-turso.ts --annotations PATH [--apply]");
    return;
  }

  const envelope: unknown = JSON.parse(await readFile(args.annotations!, "utf8"));
  const source = parseRoadmapAnnotationsBackfillFile(envelope);
  const report = await backfillRoadmapAnnotationsToRemote(
    source.annotations,
    source.aliases,
    createTursoRoadmapAnnotationsRemote(),
    args.apply,
  );
  console.log(JSON.stringify(report, null, 2));
  if (report.conflictingIds.length > 0 || report.conflictingAliases.length > 0) process.exitCode = 3;
}

main().catch((error: unknown) => {
  console.error(`backfill-roadmap-annotations-to-turso: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
});
