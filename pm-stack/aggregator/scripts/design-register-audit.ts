// #8986 slices 4-5: run the read-only design-register audit and write a
// report. Reads GitHub with the Projector App's read-only installation token
// (or an explicit read token), docs from a checkout of main, and the cached
// Project #4 snapshot from a fleet-feed file. Writes only report files; never
// GitHub or the board. Incomplete inputs still write a report and exit nonzero.
//
// Usage: bun run scripts/design-register-audit.ts --feed <feed.json> --repo-root <checkout> (--out <report.md> [--json <report.json>] | --out-dir <dated-report-directory>)
// Token: Projector App credentials, or GITHUB_TOKEN/GH_TOKEN with issues read access.
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname, join, resolve, sep } from "node:path";
import { apiTokenFor } from "../../projector/src/github.ts";
import { auditDesignRegister } from "../src/design-register-audit.ts";
import { collectRegisterInput } from "../src/design-register-collect.ts";
import { renderRegisterReport } from "../src/design-register-report.ts";
import {
  exitCodeForAuditStatus,
  parseDesignRegisterAuditArgs,
  reportPaths,
} from "../src/design-register-audit-cli.ts";
import type { BoardSnapshot } from "../src/design-boards.ts";

const parsed = parseDesignRegisterAuditArgs(process.argv.slice(2));
if (!parsed.ok) {
  console.error(`design-register-audit: ${parsed.error}`);
  console.error(
    "usage: --feed <feed.json> --repo-root <checkout> (--out <report.md> [--json <report.json>] | --out-dir <dated-report-directory>)",
  );
  process.exit(2);
}
const args = parsed.args;

// Prefer the Projector App installation token (whose installed permissions are
// read-only for the source repositories). Explicit tokens remain available
// for manual runs and test harnesses. A credential failure is represented by
// the collector as an incomplete audit, so the dated report is still written.
let token = "";
if (process.env.GITHUB_APP_ID && process.env.GITHUB_APP_PRIVATE_KEY) {
  try {
    token = (await apiTokenFor(process.env, "developing-today/code")).token;
  } catch {
    token = "";
  }
}
if (!token) token = process.env.GITHUB_TOKEN ?? process.env.GH_TOKEN ?? "";

let board: BoardSnapshot | null = null;
try {
  const feed = JSON.parse(await readFile(args.feedPath, "utf8")) as { designBoards?: unknown };
  const boards = Array.isArray(feed.designBoards) ? (feed.designBoards as { number?: unknown }[]) : [];
  board = (boards.find((b) => b && b.number === 4) as BoardSnapshot | undefined) ?? null;
} catch {
  board = null; // the audit reports the board as unavailable
}

const base = resolve(args.repoRoot);
const input = await collectRegisterInput({
  token,
  board,
  readDoc: async (path) => {
    const full = resolve(join(base, path));
    if (!full.startsWith(base + sep)) return null;
    try {
      return await readFile(full, "utf8");
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code === "ENOENT") return null;
      throw e;
    }
  },
});
const report = auditDesignRegister(input);
const outputs = reportPaths(args, report.status, report.runAt);
await mkdir(dirname(outputs.markdown), { recursive: true });
await writeFile(outputs.markdown, renderRegisterReport(report));
if (outputs.json) await writeFile(outputs.json, JSON.stringify(report, null, 2) + "\n");
console.log(`design register audit: ${report.status}, ${report.counts.findings} findings, ${report.gaps.length} gaps`);
process.exitCode = exitCodeForAuditStatus(report.status);
