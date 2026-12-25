#!/usr/bin/env bun
// Export the current alerts.* ledger before a shared-schema cutover.
// Dry-run is the default. Command line: --output PATH [--apply]
// [--replace]; parse the complete contract before any remote read or file write.
import { randomBytes } from "node:crypto";
import { link, mkdir, readFile, rename, unlink, writeFile } from "node:fs/promises";
import { dirname } from "node:path";
import { getTursoStoreClient } from "../src/turso-stores.ts";
import { parseAlertsBackfillFile } from "../src/alerts-backfill.ts";

interface Args {
  output?: string;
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
    if (arg === "--output" || arg.startsWith("--output=")) {
      if (args.output !== undefined) throw new UsageError("--output may be supplied only once");
      const value = arg === "--output" ? argv[++i] : arg.slice("--output=".length);
      if (!value || value.startsWith("-")) throw new UsageError("--output requires a path");
      args.output = value;
      continue;
    }
    throw new UsageError(`unexpected argument: ${arg}`);
  }
  if (!args.output) throw new UsageError("usage: export-alerts-from-legacy.ts --output PATH [--apply] [--replace]");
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

async function main(argv = process.argv.slice(2)): Promise<number> {
  let args: Args;
  try {
    args = parseArgs(argv);
  } catch (error) {
    console.error(`export-alerts-from-legacy: ${error instanceof Error ? error.message : String(error)}`);
    return 2;
  }
  if (args.help) {
    console.log("usage: export-alerts-from-legacy.ts --output PATH [--apply] [--replace]");
    return 0;
  }

  const db = await getTursoStoreClient();
  if (!db) throw new Error("legacy alerts Turso store is unavailable");
  const [incidents, rawEvents, notificationSends] = await Promise.all([
    db.query<Record<string, unknown>>("select * from alerts.incidents order by id"),
    db.query<Record<string, unknown>>("select * from alerts.incident_events order by id"),
    db.query<Record<string, unknown>>("select * from alerts.notification_sends order by id"),
  ]);
  const incidentEvents = rawEvents.map((row) => ({
    ...row,
    id: typeof row.id === "number" ? row.id : Number(row.id),
    detail: typeof row.detail === "string" ? (JSON.parse(row.detail) as unknown) : row.detail,
  }));
  const sends = notificationSends.map((row) => ({
    ...row,
    id: typeof row.id === "number" ? row.id : Number(row.id),
  }));
  const envelope = parseAlertsBackfillFile({
    incidents,
    incident_events: incidentEvents,
    notification_sends: sends,
  });
  if (args.apply) {
    const serialized = `${JSON.stringify(envelope, null, 2)}\n`;
    await writeAtomically(args.output!, serialized, args.replace);
    const restored = parseAlertsBackfillFile(JSON.parse(await readFile(args.output!, "utf8")));
    if (JSON.stringify(restored) !== JSON.stringify(envelope)) {
      throw new Error("restored legacy alert export did not match the validated source rows");
    }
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
      console.error(`export-alerts-from-legacy: ${error instanceof Error ? error.message : String(error)}`);
      process.exitCode = 1;
    });
}
