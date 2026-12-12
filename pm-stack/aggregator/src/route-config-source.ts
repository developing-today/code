// Where the weekly review reads the route config from (#13591).
//
// Proposal PRs branch from origin/<base> (quota-reweight-pr.ts), so
// the weights the review folds over must be the ones committed there,
// not whatever the checkout under --repo-root holds: that tree may be
// on another branch, dirty, or mid-conflict. On 2026-12-07 the laptop
// checkout held an unresolved stash conflict in .opencode/opencode.jsonc
// and the job died parsing its first '<'.
//
// A --route-config path inside the repo root is read as committed at
// origin/<base> (after fetching base). A path outside the repo root is
// a file the caller chose on purpose and is read as given. If the
// committed copy cannot be read (no remote, path not tracked), the
// working file is read instead and the source says so.
import { readFile } from "node:fs/promises";
import { isAbsolute, relative, resolve, sep } from "node:path";
import type { CommandRunner } from "./quota-reweight-pr.ts";

export type RouteConfigSource =
  | { kind: "committed"; ref: string; path: string }
  | { kind: "file"; path: string; reason: string };

export type RouteConfigText = { text: string; source: RouteConfigSource };

/** The repo-relative path of `file`, or null when it is outside `repoRoot`. */
export function pathInRepo(repoRoot: string, file: string): string | null {
  const rel = relative(resolve(repoRoot), resolve(file));
  if (rel === "" || rel.startsWith("..") || isAbsolute(rel)) return null;
  return rel.split(sep).join("/");
}

/** Read the route config the review should fold over; see the module note. */
export async function readRouteConfig(args: {
  file: string;
  repoRoot: string;
  base: string;
  runner: CommandRunner;
  gitPath?: string;
  read?: (path: string) => Promise<string>;
}): Promise<RouteConfigText> {
  const read = args.read ?? ((p: string) => readFile(p, "utf8"));
  const git = args.gitPath ?? "git";
  const rel = pathInRepo(args.repoRoot, args.file);
  if (rel === null) {
    return { text: await read(args.file), source: { kind: "file", path: args.file, reason: "outside the repo root" } };
  }
  const ref = `origin/${args.base}`;
  const fetched = await args.runner(git, ["fetch", "origin", args.base], { cwd: args.repoRoot });
  const shown =
    fetched.code === 0 ? await args.runner(git, ["show", `${ref}:${rel}`], { cwd: args.repoRoot }) : fetched;
  if (shown.code === 0) {
    return { text: shown.stdout, source: { kind: "committed", ref, path: rel } };
  }
  const why = shown.stderr.trim().split("\n")[0] || `git exit ${shown.code}`;
  return {
    text: await read(args.file),
    source: { kind: "file", path: args.file, reason: `${ref}:${rel} unreadable (${why})` },
  };
}

/** One line for the job's log naming where the route config came from. */
export function describeRouteConfigSource(source: RouteConfigSource): string {
  return source.kind === "committed"
    ? `route config read as committed at ${source.ref}:${source.path}`
    : `route config read from the file ${source.path} (${source.reason})`;
}
