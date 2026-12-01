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
        stdioBin: stdioBinCandidates.find((p) => fs.existsSync(p)) ?? null,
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
  }

  return mergeTargets(baseTargets, overrides);
}

function mergeTargets(base, overrides = {}) {
  if (!overrides || typeof overrides !== 'object') return base;
  return {
    ...base,
    ...overrides,
    apps: { ...(base.apps ?? {}), ...(overrides.apps ?? {}) },
    crates: { ...(base.crates ?? {}), ...(overrides.crates ?? {}) },
    wasmModules: { ...(base.wasmModules ?? {}), ...(overrides.wasmModules ?? {}) },
    stdioCommands: { ...(base.stdioCommands ?? {}), ...(overrides.stdioCommands ?? {}) },
  };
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
