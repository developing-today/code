#!/usr/bin/env bun
// Backfill fleet-feed.json into the shared agg_feed_snapshots table
// before a later writer cutover. Dry-run is the default; the source
// file is retained. Command line: --feed PATH [--apply], or
// standalone --help. Parse the complete command line before file
// reads or Turso network access.
import { readFile } from "node:fs/promises";
import { createTursoFeedRemote } from "../src/remote-stores.ts";
import { backfillFeedToRemote, parseFeedBackfillFile } from "../src/feed-backfill.ts";

interface Args {
  feed?: string;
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
    if (arg === "--feed" || arg.startsWith("--feed=")) {
      if (args.feed !== undefined) throw new UsageError("--feed may be supplied only once");
      const value = arg === "--feed" ? argv[++i] : arg.slice("--feed=".length);
      if (!value || value.startsWith("-")) throw new UsageError("--feed requires a path");
      args.feed = value;
      continue;
    }
    throw new UsageError(`unexpected argument: ${arg}`);
  }
  if (!args.feed) throw new UsageError("usage: backfill-feed-to-turso.ts --feed PATH [--apply]");
  return args;
}

async function main(): Promise<void> {
  let args: Args;
  try {
    args = parseArgs(process.argv.slice(2));
  } catch (error) {
    console.error(`backfill-feed-to-turso: ${error instanceof Error ? error.message : String(error)}`);
    process.exitCode = 2;
    return;
  }
  if (args.help) {
    console.log("usage: backfill-feed-to-turso.ts --feed PATH [--apply]");
    return;
  }

  // The snapshot hash covers the file's exact bytes, so the parse
  // takes the file text rather than a pre-parsed document.
  const text = await readFile(args.feed!, "utf8");
  const source = parseFeedBackfillFile(text);
  const report = await backfillFeedToRemote(source, createTursoFeedRemote(), args.apply);
  console.log(JSON.stringify(report, null, 2));
  if (report.conflictingKeys.length > 0) process.exitCode = 3;
}

main().catch((error: unknown) => {
  console.error(`backfill-feed-to-turso: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
});
