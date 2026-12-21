#!/usr/bin/env bun
// Curate one explicit outcome relationship into the aggregator JSONL sidecar.
// Command line: --record PATH [--apply], or standalone --help. The complete
// command line is parsed before reading the record or writing the sidecar.
import { readFile } from "node:fs/promises";
import { loadConfig } from "../src/config.ts";
import { appendOutcomeQualityLink, parseOutcomeQualityLink } from "../src/outcome-quality-links.ts";

interface Args {
  record?: string;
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
    if (arg === "--record" || arg.startsWith("--record=")) {
      if (args.record !== undefined) throw new UsageError("--record may be supplied only once");
      const value = arg === "--record" ? argv[++i] : arg.slice("--record=".length);
      if (!value || value.startsWith("-")) throw new UsageError("--record requires a path");
      args.record = value;
      continue;
    }
    throw new UsageError(`unexpected argument: ${arg}`);
  }
  if (!args.record) throw new UsageError("usage: curate-outcome-quality-link.ts --record PATH [--apply]");
  return args;
}

async function main(): Promise<void> {
  let args: Args;
  try {
    args = parseArgs(process.argv.slice(2));
  } catch (error) {
    console.error(`curate-outcome-quality-link: ${error instanceof Error ? error.message : String(error)}`);
    process.exitCode = 2;
    return;
  }
  if (args.help) {
    console.log("usage: curate-outcome-quality-link.ts --record PATH [--apply]");
    return;
  }

  const record = parseOutcomeQualityLink(JSON.parse(await readFile(args.record!, "utf8")));
  if (!args.apply) {
    console.log(JSON.stringify({ status: "validated_no_write", record }, null, 2));
    return;
  }
  const status = await appendOutcomeQualityLink(loadConfig().outcomeQualityLinksFile, record);
  console.log(JSON.stringify({ status, record }, null, 2));
}

main().catch((error: unknown) => {
  console.error(`curate-outcome-quality-link: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
});
