#!/usr/bin/env bun
// Backfill registry.json into the shared agg_identity_sessions table
// before a later writer cutover. Dry-run is the default; the source
// file is retained. Command line: --registry PATH [--apply], or
// standalone --help. Parse the complete command line before file
// reads or Turso network access.
import { readFile } from "node:fs/promises";
import { createTursoIdentityRegistryRemote } from "../src/remote-stores.ts";
import {
  backfillIdentityRegistryToRemote,
  parseIdentityRegistryBackfillFile,
} from "../src/identity-registry-backfill.ts";

interface Args {
  registry?: string;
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
    if (arg === "--registry" || arg.startsWith("--registry=")) {
      if (args.registry !== undefined) throw new UsageError("--registry may be supplied only once");
      const value = arg === "--registry" ? argv[++i] : arg.slice("--registry=".length);
      if (!value || value.startsWith("-")) throw new UsageError("--registry requires a path");
      args.registry = value;
      continue;
    }
    throw new UsageError(`unexpected argument: ${arg}`);
  }
  if (!args.registry) throw new UsageError("usage: backfill-identity-registry-to-turso.ts --registry PATH [--apply]");
  return args;
}

async function main(): Promise<void> {
  let args: Args;
  try {
    args = parseArgs(process.argv.slice(2));
  } catch (error) {
    console.error(`backfill-identity-registry-to-turso: ${error instanceof Error ? error.message : String(error)}`);
    process.exitCode = 2;
    return;
  }
  if (args.help) {
    console.log("usage: backfill-identity-registry-to-turso.ts --registry PATH [--apply]");
    return;
  }

  const envelope: unknown = JSON.parse(await readFile(args.registry!, "utf8"));
  const source = parseIdentityRegistryBackfillFile(envelope);
  const report = await backfillIdentityRegistryToRemote(source, createTursoIdentityRegistryRemote(), args.apply);
  console.log(JSON.stringify(report, null, 2));
  if (report.conflictingKeys.length > 0) process.exitCode = 3;
}

main().catch((error: unknown) => {
  console.error(`backfill-identity-registry-to-turso: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
});
