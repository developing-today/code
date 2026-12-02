// #8986 slice 4: run the read-only design-register audit once and write a
// dated report. Reads GitHub with a read token, docs from a checkout of main,
// and the cached Project #4 snapshot from a fleet feed file. Writes only the
// report files named on the command line; never GitHub or the board.
//
// Usage: bun run scripts/design-register-audit.ts --feed <feed.json> --repo-root <checkout> --out <report.md> [--json <report.json>]
// Token: GITHUB_TOKEN or GH_TOKEN (read access to issues).
import { readFile, writeFile } from "node:fs/promises";
import { join, resolve, sep } from "node:path";
import { auditDesignRegister } from "../src/design-register-audit.ts";
import { collectRegisterInput } from "../src/design-register-collect.ts";
import { renderRegisterReport } from "../src/design-register-report.ts";
import type { BoardSnapshot } from "../src/design-boards.ts";

function arg(name: string): string | undefined {
  const i = process.argv.indexOf(name);
  return i >= 0 ? process.argv[i + 1] : undefined;
}

const feedPath = arg("--feed");
const root = arg("--repo-root");
const out = arg("--out");
const jsonOut = arg("--json");
const token = process.env.GITHUB_TOKEN ?? process.env.GH_TOKEN ?? "";
if (!feedPath || !root || !out || !token) {
  console.error(
    "usage: --feed <feed.json> --repo-root <checkout> --out <report.md> [--json <report.json>]; needs GITHUB_TOKEN",
  );
  process.exit(2);
}

let board: BoardSnapshot | null = null;
try {
  const feed = JSON.parse(await readFile(feedPath, "utf8")) as { designBoards?: unknown };
  const boards = Array.isArray(feed.designBoards) ? (feed.designBoards as { number?: unknown }[]) : [];
  board = (boards.find((b) => b && b.number === 4) as BoardSnapshot | undefined) ?? null;
} catch {
  board = null; // the audit reports the board as unavailable
}

const base = resolve(root);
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
await writeFile(out, renderRegisterReport(report));
if (jsonOut) await writeFile(jsonOut, JSON.stringify(report, null, 2) + "\n");
console.log(`design register audit: ${report.status}, ${report.counts.findings} findings, ${report.gaps.length} gaps`);
