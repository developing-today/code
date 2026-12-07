#!/usr/bin/env bun
// Export the canonical agg_alerts_* rows before switching the alert ledger
// back to its legacy alerts.* tables. Dry-run is the default. Command line:
// --output PATH [--apply] [--replace]; parse the entire contract before
// resolving the remote client or writing any file.
import { randomBytes } from "node:crypto";
import { link, mkdir, readFile, rename, unlink, writeFile } from "node:fs/promises";
import { dirname } from "node:path";
import { createTursoAlertsRemote } from "../src/remote-stores.ts";
import { parseAlertsBackfillFile } from "../src/alerts-backfill.ts";

interface Args {
  output?: string;
  apply: boolean;
  replace: boolean;
  help: boolean;
}

class UsageError extends Error {}

export function parseArgs(argv: string[]): Args {
  if (argv.length === 1 && argv[0] === "--help") {
    return { apply: false, replace: false, help: true };
  }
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
    if (arg === "--output" || arg.startsWith("--output=")) {
      if (args.output !== undefined) throw new UsageError("--output may be supplied only once");
      const value = arg === "--output" ? argv[++i] : arg.slice("--output=".length);
      if (!value || value.startsWith("-")) throw new UsageError("--output requires a path");
      args.output = value;
      continue;
    }
    throw new UsageError(`unexpected argument: ${arg}`);
  }
  if (!args.output) throw new UsageError("usage: export-alerts-from-turso.ts --output PATH [--apply] [--replace]");
  if (args.replace && !args.apply) throw new UsageError("--replace requires --apply");
  return args;
}

async function writeAtomically(path: string, data: string, replace: boolean): Promise<void> {
  await mkdir(dirname(path), { recursive: true });
  const temp = `${path}.tmp-${process.pid}-${randomBytes(6).toString("hex")}`;
  await writeFile(temp, data, { flag: "wx", mode: 0o600 });
  try {
    if (replace) await rename(temp, path);
    else {
      await link(temp, path);
      await unlink(temp);
    }
  } catch (error) {
    await unlink(temp).catch(() => {});
    throw error;
  }
}

export async function writeAlertsSnapshot(output: string, envelope: unknown, replace: boolean): Promise<void> {
  const validated = parseAlertsBackfillFile(envelope);
  await writeAtomically(output, `${JSON.stringify(envelope, null, 2)}\n`, replace);
  const restored = parseAlertsBackfillFile(JSON.parse(await readFile(output, "utf8")));
  if (JSON.stringify(restored) !== JSON.stringify(validated)) {
    throw new Error("restored alert export did not match the validated Turso rows");
  }
}

async function main(argv = process.argv.slice(2)): Promise<number> {
  let args: Args;
  try {
    args = parseArgs(argv);
  } catch (error) {
    console.error(`export-alerts-from-turso: ${error instanceof Error ? error.message : String(error)}`);
    return 2;
  }
  if (args.help) {
    console.log("usage: export-alerts-from-turso.ts --output PATH [--apply] [--replace]");
    return 0;
  }

  const envelope = await createTursoAlertsRemote().loadAll();
  if (args.apply) {
    await writeAlertsSnapshot(args.output!, envelope, args.replace);
  }
  console.log(
    JSON.stringify({
      mode: args.apply ? "apply" : "dry-run",
      output: args.output,
      incidents: envelope.incidents.length,
      incident_events: envelope.incident_events.length,
      notification_sends: envelope.notification_sends.length,
    }),
  );
  return 0;
}

if (import.meta.main) {
  main()
    .then((code) => {
      process.exitCode = code;
    })
    .catch((error: unknown) => {
      console.error(`export-alerts-from-turso: ${error instanceof Error ? error.message : String(error)}`);
      process.exitCode = 1;
    });
}
