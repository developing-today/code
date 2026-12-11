#!/usr/bin/env bun
// Score the C4.3 day-type and spike-day SHADOW records against the
// realized outcomes in the aggregator snapshot store, and compare
// each adjustment with the unadjusted v1 wall on the same records
// (#13259 criterion 3; C4 design §5 earn-in). Read-only: this
// command writes nothing to the store, the shadow stream or the
// forecast product; its outputs are the files named on the command
// line.
//
//   bun run scripts/quota-daytype-earnin.ts --store-dir <dir> \
//     --shadow <quota-daytype-shadow.jsonl> [--report-out <md>] \
//     [--json-out <json>] [--as-of <iso>]
//
// (Committed as the package.json script `earnin:daytype-adjustments`.)
//
// --as-of defaults to the newest snapshot reading, never the wall
// clock. Argument contract (#3352): the whole command line is
// declared here and parsed strictly before any file is read; an
// unknown argument or a valueless option is a usage error (exit 2).
import { readFile, writeFile } from "node:fs/promises";
import { SnapshotStore } from "../src/snapshots.ts";
import type { DayTypeShadowRecord } from "../src/quota-daytype-adjustment.ts";
import { renderEarninReport, scoreShadowRecords, seriesFromSnapshots } from "../src/quota-daytype-earnin.ts";

const VALUE_OPTIONS = ["--store-dir", "--shadow", "--report-out", "--json-out", "--as-of"] as const;
type ValueOption = (typeof VALUE_OPTIONS)[number];

function usageError(message: string): never {
  console.error(`quota-daytype-earnin: ${message}`);
  console.error(
    "usage: quota-daytype-earnin --store-dir <dir> --shadow <quota-daytype-shadow.jsonl> [--report-out <md>] [--json-out <json>] [--as-of <iso>]",
  );
  process.exit(2);
}

function parseArgs(argv: string[]): Record<ValueOption, string | undefined> {
  const out: Record<ValueOption, string | undefined> = {
    "--store-dir": undefined,
    "--shadow": undefined,
    "--report-out": undefined,
    "--json-out": undefined,
    "--as-of": undefined,
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i] as string;
    const eq = arg.indexOf("=");
    const name = (eq >= 0 ? arg.slice(0, eq) : arg) as ValueOption;
    if (!VALUE_OPTIONS.includes(name)) {
      usageError(`unknown argument '${arg}'; refusing to run, no files read or written`);
    }
    let value: string | undefined;
    if (eq >= 0) {
      value = arg.slice(eq + 1);
    } else {
      value = argv[i + 1];
      if (value !== undefined) i++;
    }
    if (value === undefined || value.trim() === "" || value.startsWith("--")) {
      usageError(`option '${name}' requires a non-empty value; refusing to run, no files read or written`);
    }
    out[name] = value;
  }
  return out;
}

async function loadShadow(path: string): Promise<DayTypeShadowRecord[]> {
  const out: DayTypeShadowRecord[] = [];
  let malformed = 0;
  for (const line of (await readFile(path, "utf8")).split("\n")) {
    if (!line.trim()) continue;
    try {
      const r = JSON.parse(line) as DayTypeShadowRecord;
      if (r.kind !== "daytype_shadow" || typeof r.issued_at !== "string" || !r.subject || !r.unadjusted) {
        malformed++;
        continue;
      }
      out.push(r);
    } catch {
      malformed++;
    }
  }
  if (malformed) console.error(`quota-daytype-earnin: skipped ${malformed} malformed line(s) in ${path}`);
  return out;
}

async function main(): Promise<void> {
  const args = parseArgs(process.argv.slice(2));
  const storeDir = args["--store-dir"];
  if (!storeDir) usageError("--store-dir is required; refusing to run, no files read or written");
  const shadowPath = args["--shadow"];
  if (!shadowPath) usageError("--shadow is required; refusing to run, no files read or written");
  let asOfMs: number | undefined;
  if (args["--as-of"] !== undefined) {
    asOfMs = Date.parse(args["--as-of"]);
    if (!Number.isFinite(asOfMs)) usageError(`--as-of '${args["--as-of"]}' is not a parseable instant`);
  }

  const records = await new SnapshotStore(storeDir).readAll();
  if (!records.length) {
    console.error(`quota-daytype-earnin: no snapshot records in ${storeDir} — nothing to score against`);
    process.exit(1);
  }
  if (asOfMs === undefined) {
    asOfMs = records.reduce((max, r) => Math.max(max, Date.parse(r.ts) || 0), 0);
  }
  const shadow = await loadShadow(shadowPath);
  const report = scoreShadowRecords({ records: shadow, seriesFor: seriesFromSnapshots(records), asOfMs });
  const md = renderEarninReport(report);
  if (args["--report-out"]) {
    await writeFile(args["--report-out"], md, "utf8");
  } else {
    console.log(md);
  }
  if (args["--json-out"]) {
    await writeFile(args["--json-out"], JSON.stringify(report, null, 2) + "\n", "utf8");
  }
  console.error(
    `quota-daytype-earnin: ${records.length} snapshot records, ${shadow.length} shadow lines, ${report.scored} scored; ` +
      report.comparisons.map((c) => `${c.adjustment} ${c.verdict}`).join(", "),
  );
}

await main();
