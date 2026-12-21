import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { MissingArtifactError } from './assertions.mjs';

export const CANONICAL_SUITES = Object.freeze([
  'platforms',
  'permissions',
  'layout',
  'games',
  'social',
  'knowledge',
  'viewers',
  'protocols',
  'default-view',
  'pipeline',
]);

export const CANONICAL_TIERS = Object.freeze([1, 2, 3, 4]);

export const DEFAULT_TARGET_REPO = '/home/antigravity/developing-today/code';
export const DEFAULT_FLEET_REPO = '/home/antigravity/developing-today/fleet';
export const DEFAULT_DRIVE_ROOT_ID = '1ZNKbOdDAIMMA8cX3-NmCjXIwvJKca3Za';

export const ALL_FEATURE_IDS = Object.freeze(
  Array.from({ length: 73 }, (_, i) => i + 1),
);

const TOOLCHAIN_PATH_PREFIXES = [
  '/home/antigravity/.local/bin',
  '/usr/local/bun/bin',
  '/opt/cargo/bin',
  '/opt/nvm/current/bin',
  '/opt/antigravity/bin',
];

/**
 * Return an environment object with the VM's pinned toolchain directories
 * prepended idempotently onto PATH, and preserve CARGO_HOME / RUSTUP_HOME.
 */
export function buildToolchainEnv(extraEnv = {}) {
  const existing = (process.env.PATH ?? '').split(':').filter(Boolean);
  const merged = [];
  for (const dir of [...TOOLCHAIN_PATH_PREFIXES, ...existing]) {
    if (!merged.includes(dir)) merged.push(dir);
  }
  return {
    ...process.env,
    CARGO_HOME: process.env.CARGO_HOME || '/opt/cargo',
    RUSTUP_HOME: process.env.RUSTUP_HOME || '/opt/rustup',
    PLAYWRIGHT_BROWSERS_PATH: process.env.PLAYWRIGHT_BROWSERS_PATH || '/opt/ms-playwright',
    ...extraEnv,
    PATH: merged.join(':'),
  };
}

/**
 * Bootstrap process.env.PATH once at harness startup.
 */
export function ensureToolchainPath() {
  const env = buildToolchainEnv();
  process.env.PATH = env.PATH;
  if (!process.env.CARGO_HOME) process.env.CARGO_HOME = env.CARGO_HOME;
  if (!process.env.RUSTUP_HOME) process.env.RUSTUP_HOME = env.RUSTUP_HOME;
  return env;
}

function existingPath(p) {
  return p && fs.existsSync(p) ? p : null;
}

function isExecutableFile(p) {
  if (!p || !fs.existsSync(p)) return false;
  try {
    const st = fs.statSync(p);
    if (!st.isFile()) return false;
    if ((st.mode & 0o111) === 0) return false;
    fs.accessSync(p, fs.constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

const GIT_PSEUDO_REFS = new Set([
  'HEAD',
  'FETCH_HEAD',
  'ORIG_HEAD',
  'MERGE_HEAD',
  'CHERRY_PICK_HEAD',
  'REVERT_HEAD',
  'BISECT_HEAD',
  'AUTO_MERGE',
]);

/**
 * Normalize a candidate local branch name, stripping a single optional leading
 * `refs/heads/` prefix and enforcing git branch ref-format validation:
 * rejects non-branch `refs/*` (including nested `refs/heads/refs/*`), git
 * pseudo-refs (`HEAD`, `FETCH_HEAD`, etc.), raw 7–64 char hex SHAs, ASCII/C1
 * control characters and whitespace, leading/trailing/consecutive slashes,
 * leading `-`, forbidden git ref characters (`~`, `^`, `:`, `@`, `\`, `*`,
 * `?`, `[`, `..`), and invalid path segments (leading/trailing `.` or `.lock`).
 */
export function normalizeBranchCandidate(value) {
  if (typeof value !== 'string') return null;
  let trimmed = value.trim();
  if (!trimmed) return null;
  if (trimmed.startsWith('refs/heads/')) {
    trimmed = trimmed.slice('refs/heads/'.length);
  } else if (trimmed.startsWith('refs/')) {
    // Non-branch ref namespace (e.g. refs/tags/*, refs/remotes/*) — not a local branch name.
    return null;
  }
  if (
    !trimmed
    || GIT_PSEUDO_REFS.has(trimmed)
    || trimmed.startsWith('refs/')
    || trimmed.startsWith('/')
    || trimmed.endsWith('/')
    || trimmed.includes('//')
    || trimmed.startsWith('-')
    || /[\x00-\x1f\x7f\u0080-\u009f\s]/.test(trimmed)
    || /^[0-9a-f]{7,64}$/i.test(trimmed)
    || /[~^:@\\*?[]|\.\./.test(trimmed)
    || trimmed.split('/').some((seg) => !seg || seg.startsWith('.') || seg.endsWith('.') || seg.endsWith('.lock'))
  ) {
    return null;
  }
  return trimmed;
}

/**
 * Resolve the active git branch name for Drive parity lookups:
 * 1. Explicit non-HEAD local branch ref (normalizing `refs/heads/` and excluding non-branch refs, SHAs, and rev expressions)
 * 2. `git -C repoRoot rev-parse --abbrev-ref HEAD`
 * 3. Detached-HEAD fallback to `PR_SERIES_MANIFEST.json`'s `.branch` field (validated via `normalizeBranchCandidate`)
 * 4. Fail-closed `null` on empty/non-git repos or unresolved non-branch refs.
 */
export function resolveGitBranchName(repoRoot, headRef = 'HEAD', manifestPath = null) {
  const direct = normalizeBranchCandidate(headRef);
  if (direct) return direct;
  if (repoRoot && fs.existsSync(repoRoot)) {
    try {
      const out = execFileSync('git', ['-C', repoRoot, 'rev-parse', '--abbrev-ref', 'HEAD'], {
        env: buildToolchainEnv(),
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'ignore'],
      }).trim();
      if (out && out !== 'HEAD') return out;
    } catch {
      // Not a git repo or detached HEAD — fall through to manifest fallback
    }
  }
  const candidateManifest = manifestPath ?? (repoRoot ? path.join(repoRoot, 'PR_SERIES_MANIFEST.json') : null);
  if (candidateManifest && fs.existsSync(candidateManifest)) {
    try {
      const parsed = JSON.parse(fs.readFileSync(candidateManifest, 'utf8'));
      const manifestBranch = normalizeBranchCandidate(parsed?.branch);
      if (manifestBranch) return manifestBranch;
    } catch {
      // Ignore malformed manifest; manifest verification reports violations directly
    }
  }
  return null;
}

/**
 * Discover read-only target paths and artifacts from `repoRoot` and `fleetRoot`.
 * Works identically for the real developing-today/code repo, a compliant
 * mktemp -d fixture repo, or an empty mktemp -d repo (returning null entries
 * for anything absent so tests fail honestly with MissingArtifactError).
 */
export function discoverTargets(repoRoot, fleetRoot = null, overrides = {}) {
  const resolvedRepo = repoRoot ? path.resolve(repoRoot) : null;
  const resolvedFleet = fleetRoot ? path.resolve(fleetRoot) : null;

  const idRoot = resolvedRepo ? path.join(resolvedRepo, 'pkgs', 'id') : null;
  const appsDir = idRoot ? path.join(idRoot, 'apps') : null;
  const cratesDir = idRoot ? path.join(idRoot, 'crates') : null;
  const examplesDir = idRoot ? path.join(idRoot, 'examples') : null;
  const packagesDir = idRoot ? path.join(idRoot, 'packages') : null;

  const discoveredApps = {};
  if (appsDir && fs.existsSync(appsDir) && fs.statSync(appsDir).isDirectory()) {
    for (const entry of fs.readdirSync(appsDir, { withFileTypes: true }).sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0))) {
      if (!entry.isDirectory()) continue;
      const appDir = path.join(appsDir, entry.name);
      const webWasmCandidates = [
        path.join(appDir, 'web', `${entry.name}-web.wasm`),
        path.join(examplesDir, 'roc-web-wasm', 'web', 'apps', `${entry.name}-web.wasm`),
      ];
      const plazaWasmCandidates = [
        path.join(appDir, 'program', `${entry.name}.wasm`),
      ];
      const stdioBinCandidates = [
        path.join(appDir, 'stdio', `${entry.name}-stdio`),
        path.join(appDir, 'stdio', `${entry.name}`),
      ];
      discoveredApps[entry.name] = {
        id: entry.name,
        dir: appDir,
        appToml: existingPath(path.join(appDir, 'app.toml')),
        coreDir: existingPath(path.join(appDir, 'core')) ?? existingPath(path.join(appDir, 'game')),
        programMain: existingPath(path.join(appDir, 'program', 'main.roc')),
        webMain: existingPath(path.join(appDir, 'web', 'main.roc')),
        stdioMain: existingPath(path.join(appDir, 'stdio', 'main.roc')),
        webWasm: webWasmCandidates.find((p) => fs.existsSync(p)) ?? null,
        plazaWasm: plazaWasmCandidates.find((p) => fs.existsSync(p)) ?? null,
        stdioBin: stdioBinCandidates.find((p) => isExecutableFile(p)) ?? null,
      };
    }
  }

  const discoveredCrates = {};
  if (cratesDir && fs.existsSync(cratesDir) && fs.statSync(cratesDir).isDirectory()) {
    for (const entry of fs.readdirSync(cratesDir, { withFileTypes: true }).sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0))) {
      if (!entry.isDirectory()) continue;
      const crateDir = path.join(cratesDir, entry.name);
      if (fs.existsSync(path.join(crateDir, 'Cargo.toml'))) {
        discoveredCrates[entry.name] = crateDir;
      }
    }
  }

  const idBinaryCandidates = [
    overrides.idBinary,
    idRoot ? path.join(idRoot, 'target', 'release', 'id') : null,
    idRoot ? path.join(idRoot, 'target', 'debug', 'id') : null,
  ].filter(Boolean);

  const rendererCandidates = [
    overrides.rendererPath,
    examplesDir ? path.join(examplesDir, 'roc-web-wasm', 'web', 'renderer.mjs') : null,
  ].filter(Boolean);

  const baseTargets = {
    repoRoot: resolvedRepo,
    fleetRoot: resolvedFleet,
    idRoot: existingPath(idRoot),
    appsDir: existingPath(appsDir),
    cratesDir: existingPath(cratesDir),
    examplesDir: existingPath(examplesDir),
    packagesDir: existingPath(packagesDir),
    conformYaml: resolvedRepo ? existingPath(path.join(resolvedRepo, '.conform.yaml')) : null,
    manifestJson: resolvedRepo ? existingPath(path.join(resolvedRepo, 'PR_SERIES_MANIFEST.json')) : null,
    manifestMd: resolvedRepo ? existingPath(path.join(resolvedRepo, 'PR_SERIES_MANIFEST.md')) : null,
    rendererPath: rendererCandidates.find((p) => fs.existsSync(p)) ?? null,
    idBinary: idBinaryCandidates.find((p) => fs.existsSync(p)) ?? null,
    rocWorldPackage: examplesDir ? existingPath(path.join(examplesDir, 'roc-world', 'package.roc')) : null,
    rocWebWasmDir: examplesDir ? existingPath(path.join(examplesDir, 'roc-web-wasm')) : null,
    rocStdioDir: examplesDir ? existingPath(path.join(examplesDir, 'roc-stdio')) : null,
    rocHtmlDir: examplesDir ? existingPath(path.join(examplesDir, 'roc-html')) : null,
    rocGopherDir: examplesDir ? existingPath(path.join(examplesDir, 'roc-gopher')) : null,
    rocGeminiDir: examplesDir ? existingPath(path.join(examplesDir, 'roc-gemini')) : null,
    rocTelnetDir: examplesDir ? existingPath(path.join(examplesDir, 'roc-telnet')) : null,
    rocSshDir: examplesDir ? existingPath(path.join(examplesDir, 'roc-ssh')) : null,
    apps: discoveredApps,
    crates: discoveredCrates,
    wasmModules: {},
    stdioCommands: {},
  };

  for (const [appId, info] of Object.entries(discoveredApps)) {
    if (info.webWasm) baseTargets.wasmModules[`${appId}:web`] = info.webWasm;
    if (info.plazaWasm) baseTargets.wasmModules[`${appId}:plaza`] = info.plazaWasm;
    if (info.stdioBin && isExecutableFile(info.stdioBin)) {
      const normalizedKey = `apps_${appId.replace(/-/g, '_')}`;
      baseTargets.stdioCommands[normalizedKey] = {
        command: info.stdioBin,
        args: [],
        cwd: info.dir,
      };
    }
  }

  // Real compiled roc-stdio reference demo binary (strictly inside resolvedRepo)
  if (examplesDir) {
    const coreStdioDir = path.join(examplesDir, 'roc-stdio', 'demo');
    const coreStdioBin = path.join(coreStdioDir, 'roc-stdio-demo');
    if (isExecutableFile(coreStdioBin)) {
      baseTargets.stdioCommands.core_stdio = {
        command: coreStdioBin,
        args: [],
        cwd: coreStdioDir,
      };
    }
  }

  // Explicit 1:1 viewers/protocols/default-view & Tier 3-4 stdio aliases (only when executable exists inside resolvedRepo)
  const VIEWER_STDIO_ALIASES = [
    ['viewers_default_view_tui', 'default-view'],
    ['viewers_graph_tui', 'graph-explorer'],
    ['viewers_html_tui', 'html-viewer'],
    ['viewers_image_tui', 'image-viewer'],
    ['viewers_ssh_tui', 'ssh-viewer'],
    ['e2e_web_as_terminal', 'html-viewer'],
    ['e2e_game_stdio', 'chess'],
  ];
  for (const [cmdKey, appId] of VIEWER_STDIO_ALIASES) {
    const info = discoveredApps[appId];
    if (info?.stdioBin && isExecutableFile(info.stdioBin)) {
      baseTargets.stdioCommands[cmdKey] = {
        command: info.stdioBin,
        args: [],
        cwd: info.dir,
      };
    }
  }

  return mergeTargets(baseTargets, overrides);
}

function mergeTargets(base, overrides = {}) {
  if (!overrides || typeof overrides !== 'object') return base;
  const merged = {
    ...base,
    ...overrides,
    apps: { ...(base.apps ?? {}), ...(overrides.apps ?? {}) },
    crates: { ...(base.crates ?? {}), ...(overrides.crates ?? {}) },
    wasmModules: { ...(base.wasmModules ?? {}), ...(overrides.wasmModules ?? {}) },
    stdioCommands: { ...(base.stdioCommands ?? {}), ...(overrides.stdioCommands ?? {}) },
  };
  if (base.viewersSuite || overrides.viewersSuite) {
    merged.viewersSuite = { ...(base.viewersSuite ?? {}), ...(overrides.viewersSuite ?? {}) };
  }
  if (base.e2eSuite || overrides.e2eSuite) {
    merged.e2eSuite = { ...(base.e2eSuite ?? {}), ...(overrides.e2eSuite ?? {}) };
  }
  return merged;
}

export function requireAppTarget(ctx, appId) {
  const app = ctx?.targets?.apps?.[appId];
  if (!app) {
    throw new MissingArtifactError(
      `app "${appId}"`,
      ctx?.repoRoot ? path.join(ctx.repoRoot, 'pkgs', 'id', 'apps', appId) : appId,
    );
  }
  return app;
}

export function requireWasmTarget(ctx, appId, kind = 'web') {
  const key = `${appId}:${kind}`;
  const wasmPath = ctx?.targets?.wasmModules?.[key]
    ?? (kind === 'web' ? ctx?.targets?.apps?.[appId]?.webWasm : ctx?.targets?.apps?.[appId]?.plazaWasm);
  if (!wasmPath || !fs.existsSync(wasmPath)) {
    throw new MissingArtifactError(`WASM module (${key})`, wasmPath ?? key);
  }
  return wasmPath;
}

export function requireCratePath(ctx, crateName) {
  const crateDir = ctx?.targets?.crates?.[crateName]
    ?? (ctx?.repoRoot ? path.join(ctx.repoRoot, 'pkgs', 'id', 'crates', crateName) : null);
  if (!crateDir || !fs.existsSync(path.join(crateDir, 'Cargo.toml'))) {
    throw new MissingArtifactError(`Rust crate "${crateName}"`, crateDir);
  }
  return crateDir;
}

export function requireEndpoint(ctx, protocol) {
  const ep = ctx?.endpoints?.[protocol];
  if (!ep) {
    throw new MissingArtifactError(`endpoint "${protocol}"`, `ctx.endpoints.${protocol}`);
  }
  return ep;
}
