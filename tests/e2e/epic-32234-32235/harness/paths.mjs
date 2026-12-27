// Worktree and repository path resolution for Epics #32234 & #32235 E2E suite.
// Supports overriding any milestone path via env vars (WORKTREE_M1..WORKTREE_M6,
// WORKTREE_M7, REPO_ROOT), auto-detecting sibling worktrees under
// ../worktrees/* or /home/antigravity/developing-today/worktrees/*, and falling
// back cleanly to REPO_ROOT (merged tree).

import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
export const SUITE_ROOT = resolve(HERE, "..");
export const DEFAULT_REPO_ROOT = resolve(SUITE_ROOT, "../../..");

function candidateRoots() {
  const repoRoot = process.env.REPO_ROOT ? resolve(process.env.REPO_ROOT) : DEFAULT_REPO_ROOT;
  return {
    repoRoot,
    worktreeParent: resolve(repoRoot, ".."),
    canonicalWorktrees: "/home/antigravity/developing-today/worktrees",
  };
}

function findRoot(envVar, worktreeDirName, sentinelRelPath) {
  const envVal = process.env[envVar];
  if (envVal) {
    const abs = resolve(envVal);
    return existsSync(join(abs, sentinelRelPath)) ? abs : null;
  }
  const { repoRoot, worktreeParent, canonicalWorktrees } = candidateRoots();
  const candidates = [
    join(canonicalWorktrees, worktreeDirName),
    join(worktreeParent, worktreeDirName),
    repoRoot,
  ];
  for (const c of candidates) {
    if (existsSync(join(c, sentinelRelPath))) return c;
  }
  return null;
}

export function resolveM1Root() {
  return findRoot("WORKTREE_M1", "m1-event-ingest", "pkgs/github-ci/worker/src/refs.ts");
}

export function resolveM2Root() {
  const root = findRoot("WORKTREE_M2", "m2-rehost-sync", "infra/github-backup/bin/rehost_publish.py");
  if (!root) return null;
  // Require M2 marker (--include-pull-refs / generation manifest support)
  try {
    const src = readFileSync(join(root, "infra/github-backup/bin/rehost_publish.py"), "utf8");
    if (!src.includes("include-pull-refs")) return null;
  } catch {
    return null;
  }
  return root;
}

export function resolveM3Root() {
  return findRoot("WORKTREE_M3", "m3-rehost-query-api", "infra/github-backup/rehost/worker/src/api.js");
}

export function resolveM4Root() {
  const root = findRoot("WORKTREE_M4", "m4-mcpx-oauth", "pkgs/mcpx/worker/src/oauth.ts");
  if (!root) return null;
  try {
    const src = readFileSync(join(root, "pkgs/mcpx/worker/src/oauth.ts"), "utf8");
    if (!src.includes("bootstrapExchangeEndpoint")) return null;
  } catch {
    return null;
  }
  return root;
}

export function resolveM5Root() {
  return findRoot("WORKTREE_M5", "m5-fleet-hosted-tools", "pkgs/fleet/hosted-worker/src/mcp-tools.ts");
}

export function resolveM6Root() {
  const envVal = process.env.WORKTREE_M6;
  const candidates = envVal
    ? [resolve(envVal)]
    : [
        join(candidateRoots().canonicalWorktrees, "m6-mcpx-fleet-route"),
        join(candidateRoots().worktreeParent, "m6-mcpx-fleet-route"),
        candidateRoots().repoRoot,
      ];
  for (const c of candidates) {
    const idx = join(c, "pkgs/mcpx/worker/src/index.ts");
    if (!existsSync(idx)) continue;
    try {
      const src = readFileSync(idx, "utf8");
      if (src.includes("FLEET_HOSTED") || src.includes("/v1/mcp/tools")) {
        return c;
      }
    } catch {
      continue;
    }
  }
  return null;
}

export function resolveM7Root() {
  const envVal = process.env.WORKTREE_M7;
  const candidates = envVal
    ? [resolve(envVal)]
    : [
        join(candidateRoots().canonicalWorktrees, "m7-fleet-cli"),
        join(candidateRoots().worktreeParent, "m7-fleet-cli"),
        candidateRoots().repoRoot,
      ];
  for (const c of candidates) {
    const census = join(c, "pkgs/fleet/crates/fleet/src/rehost_census.rs");
    if (existsSync(census)) return c;
  }
  return null;
}

export function toFileUrl(absPath) {
  return pathToFileURL(absPath).href;
}

export async function importWorker(absPath) {
  return import(toFileUrl(absPath));
}
