#!/usr/bin/env bun
// Backfill the file-backed dashboard comments into shared_comments before
// switching PM_AGG_STORE_BACKEND to turso. Dry-run is the default. The file
// is never modified; conflicting IDs stop before any database write.
// Command line: --comments PATH [--apply], or standalone --help. Parse the
// complete command line before file reads or Turso network access.
import { readFile } from "node:fs/promises";
import { createTursoCommentsRemote } from "../src/remote-stores.ts";
import { backfillCommentsToRemote, parseCommentsBackfillFile } from "../src/comments-backfill.ts";

interface Args {
  comments?: string;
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
    if (arg === "--comments" || arg.startsWith("--comments=")) {
      if (args.comments !== undefined) throw new UsageError("--comments may be supplied only once");
      const value = arg === "--comments" ? argv[++i] : arg.slice("--comments=".length);
      if (!value || value.startsWith("-")) throw new UsageError("--comments requires a path");
      args.comments = value;
      continue;
    }
    throw new UsageError(`unexpected argument: ${arg}`);
  }
  if (!args.comments) throw new UsageError("usage: backfill-comments-to-turso.ts --comments PATH [--apply]");
  return args;
}

async function main(): Promise<void> {
  let args: Args;
  try {
    args = parseArgs(process.argv.slice(2));
  } catch (error) {
    console.error(`backfill-comments-to-turso: ${error instanceof Error ? error.message : String(error)}`);
    process.exitCode = 2;
    return;
  }
  if (args.help) {
    console.log("usage: backfill-comments-to-turso.ts --comments PATH [--apply]");
    return;
  }

  const envelope: unknown = JSON.parse(await readFile(args.comments!, "utf8"));
  const source = parseCommentsBackfillFile(envelope);
  const report = await backfillCommentsToRemote(source, createTursoCommentsRemote(), args.apply);
  console.log(JSON.stringify(report, null, 2));
  if (report.conflictingIds.length > 0) process.exitCode = 3;
}

main().catch((error: unknown) => {
  console.error(`backfill-comments-to-turso: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
});
