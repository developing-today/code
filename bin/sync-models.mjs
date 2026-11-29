#!/usr/bin/env node
// Parsed-shape contract (#3068): parsed is not validated. Every value
// this tool obtains by parsing (config files, provider/model API
// responses, local service RPCs) is shape-checked once at the parse
// boundary before it is dereferenced: a wrong shape is a named shape
// error in this tool's vocabulary, never a raw TypeError and never a
// silently half-applied value. Absence is not emptiness — a missing
// section is absent, not an empty object/array standing in for a
// measured result. Coercion is not validation. The full statement
// lives in pm-stack/aggregator/README.md ("Parsed-shape contract
// (#3068)"); the closing audit is recorded on issue #3069.
import fs from 'node:fs';
import path from 'node:path';
import { execSync } from 'node:child_process';
import { resolveHome } from './home-dir.mjs';

// #2953 (define, don't assign): store an externally-spelled key with
// define semantics, so "__proto__" becomes an own property instead of
// invoking the Object.prototype setter and "constructor"/"toString"
// shadow like any other key.
const defineValue = (obj, key, value) => {
  Object.defineProperty(obj, key, { value, writable: true, enumerable: true, configurable: true });
  return value;
};


const KNOWN_ARGS = new Set(['--dry-run', '--verbose', '-v']);
const unknownArgs = process.argv.slice(2).filter(arg => !KNOWN_ARGS.has(arg));
if (unknownArgs.length > 0) {
  console.error(`[sync-models] Error: unknown argument '${unknownArgs[0]}'`);
  console.error('Usage: sync-models.mjs [--dry-run] [--verbose|-v]');
  process.exit(2);
}

const DRY_RUN = process.argv.includes('--dry-run');
const VERBOSE = process.argv.includes('--verbose') || process.argv.includes('-v');

const ROOT_DIR = path.resolve(import.meta.dirname, '..');
// Home-resolution contract (issues #5762 / #5763): a non-empty HOME
// is the only home resolution. The old `|| '/home/user'` fallback was
// a hardcoded-user substitute directory; unset/empty HOME now fails
// loudly naming HOME instead of syncing another user's config/state.
let HOME_DIR;
try {
  HOME_DIR = resolveHome(process.env, 'sync-models (config/state paths)');
} catch (err) {
  console.error(`[sync-models] Error: ${err.message}`);
  process.exit(2);
}
// Config resolution (#591, #4544): the model catalogs this script maintains
// live in the runtime overlay (~/.local/state/opencode/opencode-runtime.jsonc),
// which the OpenCode server layers over the tracked configured default via
// OPENCODE_CONFIG. The tracked file carries deliberate configuration only,
// so these automatic rewrites never dirty the repo tree. $OPENCODE_CONFIG_PATH
// overrides everything. When no runtime overlay exists yet (pre-split
// installs), fall back to the historical chain: in a repo checkout, sync the
// repo's own .opencode/opencode.jsonc; when home-manager installs this script
// it lands alone in the Nix store, so ROOT_DIR resolves to /nix and the
// repo-relative path never exists — fall back to the deployed user config,
// which is the file the sync-models service actually maintains.
const RUNTIME_CONFIG_PATH = path.join(
  HOME_DIR,
  '.local/state/opencode/opencode-runtime.jsonc',
);
const REPO_CONFIG_PATH = path.join(ROOT_DIR, '.opencode/opencode.jsonc');
const USER_CONFIG_PATH = path.join(HOME_DIR, '.config/opencode/opencode.jsonc');
const OPENCODE_CONFIG_PATH =
  process.env.OPENCODE_CONFIG_PATH ||
  (fs.existsSync(RUNTIME_CONFIG_PATH)
    ? RUNTIME_CONFIG_PATH
    : fs.existsSync(REPO_CONFIG_PATH)
      ? REPO_CONFIG_PATH
      : USER_CONFIG_PATH);
const POLICY_PATH = path.join(import.meta.dirname, 'sync-models.policy.json');
const GEMINI_CACHE_PATH = path.join(HOME_DIR, '.gemini/antigravity_models_cache.json');
const LS_LOG_PATH = path.join(HOME_DIR, '.config/Antigravity/logs/language_server.log');

console.log(`[sync-models] Mode: ${DRY_RUN ? 'DRY-RUN (no files will be changed)' : 'APPLY'}`);

// -----------------------------------------------------------------------------
// 1. Fetch models.dev catalog
// -----------------------------------------------------------------------------
async function fetchModelsDev() {
  console.log('[sync-models] Fetching upstream models from https://models.dev/api.json...');
  try {
    const res = await fetch('https://models.dev/api.json', { signal: AbortSignal.timeout(10000) });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const data = await res.json();
    console.log(`[sync-models] Successfully loaded models.dev: ${Object.keys(data).length} providers`);
    return data;
  } catch (err) {
    console.warn(`[sync-models] Warning: Failed to fetch models.dev (${err.message}). Continuing with local sources.`);
    return null;
  }
}

// The language server listens on a random port each time it starts. Its HTTP
// port is logged rather than passed as a flag, and an HTTPS listener is logged
// the same way, so try each candidate port with each candidate token and keep
// the first one that returns a catalog.
class LiveCatalogShapeError extends Error {}

function parseLiveCatalogBody(body) {
  const isObject = (value) => value !== null && typeof value === 'object' && !Array.isArray(value);
  const describe = (value) => (value === null ? 'null' : Array.isArray(value) ? 'array' : typeof value);
  if (!isObject(body)) {
    throw new LiveCatalogShapeError(`language-server GetAvailableModels: expected a JSON object, got ${describe(body)}`);
  }
  if (!isObject(body.response)) {
    throw new LiveCatalogShapeError(`language-server GetAvailableModels: response must be an object, got ${describe(body.response)}`);
  }
  if (!isObject(body.response.models)) {
    throw new LiveCatalogShapeError(`language-server GetAvailableModels: response.models must be an object, got ${describe(body.response.models)}`);
  }
  return body.response.models;
}

async function fetchLiveCatalog() {
  const tokens = [];
  const ports = [];

  if (process.env.ANTIGRAVITY_CSRF_TOKEN) tokens.push(process.env.ANTIGRAVITY_CSRF_TOKEN);

  try {
    const ps = execSync('ps aux | grep language_server | grep -v grep', { encoding: 'utf-8' });
    for (const line of ps.split('\n')) {
      const token = line.match(/--csrf_token\s+([a-zA-Z0-9_-]+)/);
      if (token) tokens.push(token[1]);
      const port = line.match(/--http_server_port\s+(\d+)/);
      if (port && Number(port[1]) > 0) ports.push(Number(port[1]));
    }
  } catch {}

  try {
    const log = fs.readFileSync(LS_LOG_PATH, 'utf-8').split('\n').reverse();
    for (const line of log) {
      const m = line.match(/listening on random port at (\d+) for HTTP\b/);
      if (m) ports.push(Number(m[1]));
    }
  } catch {}

  for (const port of new Set(ports)) {
    for (const token of new Set(tokens)) {
      try {
        const res = await fetch(`http://127.0.0.1:${port}/exa.language_server_pb.LanguageServerService/GetAvailableModels`, {
          method: 'POST',
          headers: {
            'Content-Type': 'application/json',
            'x-codeium-csrf-token': token
          },
          body: '{}',
          signal: AbortSignal.timeout(3000)
        });
        if (!res.ok) continue;
        const models = parseLiveCatalogBody(await res.json());
        if (Object.keys(models).length > 0) return models;
      } catch (err) {
        if (err instanceof LiveCatalogShapeError) throw err;
      }
    }
  }
  return null;
}

// -----------------------------------------------------------------------------
// 2. Discover Antigravity Models (via Language Server RPC or agy CLI)
// -----------------------------------------------------------------------------
async function discoverAntigravityModels() {
  console.log('[sync-models] Discovering Antigravity models...');
  const discovered = [];

  // Try 1: Language Server RPC GetAvailableModels
  const models = await fetchLiveCatalog();
  if (models) {
    for (const [key, val] of Object.entries(models)) {
      if (key.startsWith('tab_') || key.startsWith('chat_')) continue;
      discovered.push({
        id: key,
        name: val.displayName || key,
        modelEnum: val.model,
        maxTokens: val.maxTokens || 65536,
        supportsThinking: Boolean(val.supportsThinking),
        source: 'language-server'
      });
    }
    if (discovered.length > 0) {
      console.log(`[sync-models] Discovered ${discovered.length} models from Antigravity Language Server`);
      return discovered;
    }
  }

  // Try 2: agy CLI models command
  try {
    const agyOut = execSync('agy models 2>&1', {
      encoding: 'utf-8',
      env: { ...process.env, HOME: path.join(HOME_DIR, '.gemini', 'agy-proxy-env') },
    });
    const lines = agyOut.split('\n');
    for (const line of lines) {
      const trimmed = line.trim();
      if (!trimmed || trimmed.includes('Fetching available models')) continue;
      // agy separates the id and name columns with a single tab
      // (older builds used multi-space columns); accept either.
      const parts = trimmed.split(/\t|\s{2,}/);
      if (parts.length >= 2) {
        const id = parts[0].trim();
        const name = parts[1].trim();
        discovered.push({ id, name, source: 'agy-cli' });
      } else if (parts.length === 1 && !parts[0].includes(' ')) {
        discovered.push({ id: parts[0].trim(), name: parts[0].trim(), source: 'agy-cli' });
      }
    }
    if (discovered.length > 0) {
      console.log(`[sync-models] Discovered ${discovered.length} models from agy CLI`);
      return discovered;
    }
  } catch (err) {
    console.warn(`[sync-models] agy models command failed: ${err.message}`);
  }

  return discovered;
}

// -----------------------------------------------------------------------------
// Model policy (bin/sync-models.policy.json). Per provider, keep only the newest
// model in each listed family and drop everything else. Exclusions are applied
// before picking the newest, so excluding the newest promotes the one before it.
// -----------------------------------------------------------------------------
function loadPolicy() {
  if (!fs.existsSync(POLICY_PATH)) return { families: {}, providers: {} };
  const policy = JSON.parse(fs.readFileSync(POLICY_PATH, 'utf-8'));
  for (const [name, provider] of Object.entries(policy.providers || {})) {
    for (const family of provider.keep || []) {
      if (!Object.hasOwn(policy.families || {}, family) || !policy.families[family]) {
        throw new Error(`sync-models.policy.json: ${name} keeps unknown family "${family}"`);
      }
    }
  }
  return policy;
}

const compareVersions = (a, b) => {
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    const d = (a[i] ?? 0) - (b[i] ?? 0);
    if (d !== 0) return d;
  }
  return 0;
};

// The model ids one provider should carry, given its policy.
function allowedModelIds(policy, providerPolicy, ids) {
  const excluded = new Set(providerPolicy.exclude || []);
  const newest = new Map();
  for (const id of ids) {
    if (excluded.has(id)) continue;
    for (const family of providerPolicy.keep || []) {
      const match = id.match(new RegExp(policy.families[family]));
      if (!match) continue;
      if (match[1] === undefined) continue;
      const version = match[1].replace(/-/g, '.').split('.').map(Number);
      // #6893: a capture with a non-numeric component (e.g. "2-beta")
      // maps that component to NaN, and every comparison against NaN
      // is false — the "newest" pick would silently be whichever id
      // was enumerated first. Such an id is deterministically
      // excluded from selection: it can never be a family's newest
      // model, in any input order.
      if (version.some(component => Number.isNaN(component))) break;
      const current = newest.get(family);
      // Equal versions tie-break on the id itself, so the pick is
      // the same set for every permutation of the same id list.
      if (!current || compareVersions(version, current.version) > 0 ||
          (compareVersions(version, current.version) === 0 && id > current.id)) {
        newest.set(family, { id, version });
      }
      break;
    }
  }
  return new Set([...newest.values()].map(n => n.id));
}

// -----------------------------------------------------------------------------
// Helper: Clean JSONC parser (for reading only; it drops comments)
// -----------------------------------------------------------------------------
function parseJsonc(text) {
  // #704: one string-aware scan. Comments and trailing commas are only
  // special OUTSIDE string literals; string contents are copied verbatim.
  // The old line-based stripper threw on multi-line block comments and on
  // ' // ' inside strings, and silently ate ', ]' sequences inside strings
  // (the trailing-comma regex could not tell a string from structure).
  let stripped = '';
  let i = 0;
  while (i < text.length) {
    const ch = text[i];
    if (ch === '"') {
      let j = i + 1;
      while (j < text.length && text[j] !== '"') j += text[j] === '\\' ? 2 : 1;
      stripped += text.slice(i, j + 1);
      i = j + 1;
    } else if (ch === '/' && text[i + 1] === '/') {
      while (i < text.length && text[i] !== '\n') i++;
    } else if (ch === '/' && text[i + 1] === '*') {
      const end = text.indexOf('*/', i + 2);
      i = end < 0 ? text.length : end + 2;
      stripped += ' '; // keep neighbouring tokens separated
    } else {
      stripped += ch;
      i++;
    }
  }
  // Drop trailing commas, still string-aware (a ', ]' inside a string is
  // content, not a trailing comma).
  let cleaned = '';
  let inString = false;
  for (let k = 0; k < stripped.length; k++) {
    const ch = stripped[k];
    if (inString) {
      cleaned += ch;
      if (ch === '\\') cleaned += stripped[++k] ?? '';
      else if (ch === '"') inString = false;
    } else if (ch === '"') {
      inString = true;
      cleaned += ch;
    } else if (ch === ',') {
      let m = k + 1;
      while (m < stripped.length && /\s/.test(stripped[m])) m++;
      if (stripped[m] !== '}' && stripped[m] !== ']') cleaned += ch;
    } else {
      cleaned += ch;
    }
  }
  return JSON.parse(cleaned);
}

// -----------------------------------------------------------------------------
// Helper: comment-preserving JSONC edits. The file is edited as text, one member
// at a time, so every byte outside the edited span (comments included) is kept.
// parseJsoncTree records where each value sits in the source.
// -----------------------------------------------------------------------------
function parseJsoncTree(text) {
  let i = 0;
  const fail = () => {
    throw new Error(`malformed JSONC at offset ${i}`);
  };
  const skip = () => {
    for (;;) {
      while (i < text.length && /\s/.test(text[i])) i++;
      if (text.startsWith('//', i)) {
        while (i < text.length && text[i] !== '\n') i++;
      } else if (text.startsWith('/*', i)) {
        const end = text.indexOf('*/', i + 2);
        i = end < 0 ? text.length : end + 2;
      } else {
        return;
      }
    }
  };
  const readString = () => {
    if (text[i] !== '"') fail();
    const start = i;
    i++;
    while (i < text.length && text[i] !== '"') i += text[i] === '\\' ? 2 : 1;
    if (i >= text.length) fail();
    i++;
    return { start, end: i, value: JSON.parse(text.slice(start, i)) };
  };
  const readValue = () => {
    skip();
    if (i >= text.length) fail();
    const start = i;
    if (text[i] === '{') {
      i++;
      const members = [];
      skip();
      while (text[i] !== '}') {
        if (i >= text.length) fail();
        const keyStart = i;
        const key = readString().value;
        skip();
        if (text[i] !== ':') fail();
        i++;
        const value = readValue();
        members.push({ key, keyStart, value });
        skip();
        if (text[i] === ',') {
          i++;
          skip();
        }
      }
      i++;
      return { type: 'object', start, end: i, members };
    }
    if (text[i] === '[') {
      i++;
      skip();
      while (text[i] !== ']') {
        if (i >= text.length) fail();
        readValue();
        skip();
        if (text[i] === ',') {
          i++;
          skip();
        }
      }
      i++;
      return { type: 'array', start, end: i };
    }
    if (text[i] === '"') return { type: 'scalar', start, end: readString().end };
    while (i < text.length && !/[\s,\]}\/]/.test(text[i])) i++;
    return { type: 'scalar', start, end: i };
  };
  const root = readValue();
  if (root.type !== 'object') fail();
  return root;
}

// The line's leading whitespace, used so inserted text matches its neighbours.
const lineIndent = (text, pos) => {
  const lineStart = text.lastIndexOf('\n', pos - 1) + 1;
  return text.slice(lineStart).match(/^[ \t]*/)[0];
};

const jsoncText = (value, indent) => JSON.stringify(value, null, 2).split('\n').join(`\n${indent}`);

function setJsoncMember(text, object, key, value) {
  const member = object.members.find(m => m.key === key);
  if (member) {
    const indent = lineIndent(text, member.value.start);
    return text.slice(0, member.value.start) + jsoncText(value, indent) + text.slice(member.value.end);
  }
  const objectIndent = lineIndent(text, object.start);
  const memberIndent = `${objectIndent}  `;
  const entry = `${JSON.stringify(key)}: ${jsoncText(value, memberIndent)}`;
  if (object.members.length === 0) {
    return `${text.slice(0, object.start + 1)}\n${memberIndent}${entry}\n${objectIndent}${text.slice(object.start + 1)}`;
  }
  // After the last value, so any comma or comment that followed it stays put.
  const at = object.members.at(-1).value.end;
  return `${text.slice(0, at)},\n${memberIndent}${entry}${text.slice(at)}`;
}

// Sets the value at `keys`, creating missing parents, leaving comments alone.
function setJsoncPath(text, keys, value) {
  let object = parseJsoncTree(text);
  for (let depth = 0; depth < keys.length - 1; depth++) {
    const member = object.members.find(m => m.key === keys[depth]);
    if (!member) {
      let nested = value;
      for (let d = keys.length - 1; d > depth + 1; d--) nested = { [keys[d]]: nested };
      return setJsoncMember(text, object, keys[depth], { [keys[depth + 1]]: nested });
    }
    if (member.value.type !== 'object') {
      throw new Error(
        `cannot set ${keys.join('/')}: ${keys.slice(0, depth + 1).join('/')} is a ${member.value.type}, expected object`,
      );
    }
    object = member.value;
  }
  return setJsoncMember(text, object, keys.at(-1), value);
}

// Inserts a member whose value is carried as raw source text (a provider
// block lifted verbatim from the tracked default, #16853), so the block
// lands byte-for-byte — its own comments and formatting included — instead
// of being re-serialized. Lines after the first are dedented by the source
// member's indent and re-indented to this object's member indent, which
// preserves the block's relative structure.
function setJsoncMemberRaw(text, object, key, raw, sourceIndent) {
  const objectIndent = lineIndent(text, object.start);
  const memberIndent = `${objectIndent}  `;
  const reindented = raw
    .split('\n')
    .map((line, idx) => {
      if (idx === 0) return line;
      const stripped =
        sourceIndent && line.startsWith(sourceIndent)
          ? line.slice(sourceIndent.length)
          : line;
      return stripped.trim() === '' ? stripped : memberIndent + stripped;
    })
    .join('\n');
  const entry = `${JSON.stringify(key)}: ${reindented}`;
  if (object.members.length === 0) {
    return `${text.slice(0, object.start + 1)}\n${memberIndent}${entry}\n${objectIndent}${text.slice(object.start + 1)}`;
  }
  // After the last value, so any comma or comment that followed it stays put.
  const at = object.members.at(-1).value.end;
  return `${text.slice(0, at)},\n${memberIndent}${entry}${text.slice(at)}`;
}

// Sets a raw-text value at `keys`, creating missing parent objects, leaving
// comments alone. The raw counterpart of setJsoncPath.
function setJsoncRawPath(text, keys, raw, sourceIndent) {
  let object = parseJsoncTree(text);
  for (let depth = 0; depth < keys.length - 1; depth++) {
    let member = object.members.find(m => m.key === keys[depth]);
    if (!member) {
      text = setJsoncMember(text, object, keys[depth], {});
      object = parseJsoncTree(text);
      member = object.members.find(m => m.key === keys[depth]);
    }
    if (member.value.type !== 'object') {
      throw new Error(
        `cannot set ${keys.join('/')}: ${keys.slice(0, depth + 1).join('/')} is a ${member.value.type}, expected object`,
      );
    }
    object = member.value;
  }
  return setJsoncMemberRaw(text, object, keys.at(-1), raw, sourceIndent);
}

// Removes the member at `keys` by deleting its lines (and its comma). Comments
// on other lines are kept; an inline comment on the removed member is refused
// rather than silently discarded.
function removeJsoncPath(text, keys) {
  let object = parseJsoncTree(text);
  for (const [i, key] of keys.slice(0, -1).entries()) {
    const next = object.members.find(m => m.key === key)?.value;
    if (!next) return text;
    if (next.type !== 'object') {
      throw new Error(
        `cannot remove ${keys.join('/')}: ${keys.slice(0, i + 1).join('/')} is a ${next.type}, expected object`,
      );
    }
    object = next;
  }
  const member = object.members.find(m => m.key === keys.at(-1));
  if (!member) return text;
  const lineStart = text.lastIndexOf('\n', member.keyStart - 1) + 1;
  if (text.slice(lineStart, member.keyStart).trim() !== '') {
    throw new Error(`cannot remove ${keys.join('/')}: it shares a line with other JSON`);
  }
  const lineEnd = text.indexOf('\n', member.value.end);
  const memberLineEnd = lineEnd < 0 ? text.length : lineEnd;
  const trailing = text.slice(member.value.end, memberLineEnd);
  if (trailing.includes('//') || trailing.includes('/*')) {
    const error = new Error(
      `cannot remove ${keys.join('/')}: inline comment on the member line would be lost`,
    );
    error.name = 'JsoncCommentRemovalError';
    throw error;
  }
  let end = member.value.end;
  while (text[end] === ' ' || text[end] === '\t') end++;
  if (text[end] === ',') end++;
  const newline = text.indexOf('\n', end);
  return text.slice(0, lineStart) + text.slice(newline < 0 ? text.length : newline + 1);
}

// Shape validation at the parse boundary (#2832, design #3068 Phase 2):
// parseJsonc proves the config parses; this proves the shape run() is about
// to dereference, before the first deref and before any side effect. A
// wrong-shaped entry produces one named, actionable error (config path +
// key path) instead of a raw TypeError that blocks every provider. A
// missing `provider` key is not an error: it means nothing to sync.
function validateConfigShape(config, configPath) {
  const shapeName = value =>
    value === null ? 'null' : Array.isArray(value) ? 'array' : typeof value;
  const isObject = value => value !== null && typeof value === 'object' && !Array.isArray(value);
  const fail = (keyPath, expected, value) => {
    throw new Error(
      `invalid config shape in ${configPath}: ${keyPath}: expected ${expected}, got ${shapeName(value)}`,
    );
  };
  if (!isObject(config)) fail('(root)', 'object', config);
  if (config.provider === undefined) return;
  if (!isObject(config.provider)) fail('provider', 'object', config.provider);
  for (const [name, prov] of Object.entries(config.provider)) {
    if (!isObject(prov)) fail(`provider.${name}`, 'object', prov);
    if (prov.models !== undefined && !isObject(prov.models)) {
      fail(`provider.${name}.models`, 'object', prov.models);
    }
  }
}

// Provider renames (#7333): when a provider is renamed, the tracked config
// and this script's target list move to the new id, but the runtime overlay
// can still carry the catalog under the legacy id. A target section absent
// from the overlay must never be silently skipped while its catalog sits
// orphaned under a legacy id: migrate the legacy section onto the target id
// (the instance repair applied by hand on 2026-11-07), and when no legacy
// section exists either, report the provider as absent so the run names it
// as skipped instead of in sync.
const LEGACY_PROVIDER_IDS = {
  _antigravity: ['antigravity-direct', 'antigravity'],
};

// Decide what run() should do about one sync target. Mutates `config` only
// on the migrated path (the legacy section moves onto the target id).
// Returns { outcome: 'present' }, { outcome: 'migrated', from, section },
// or { outcome: 'absent' }.
function resolveTargetProvider(config, targetProvider) {
  if (config.provider?.[targetProvider]) return { outcome: 'present' };
  for (const legacyId of LEGACY_PROVIDER_IDS[targetProvider] || []) {
    const legacy = config.provider?.[legacyId];
    if (legacy) {
      defineValue(config.provider, targetProvider, legacy);
      delete config.provider[legacyId];
      return { outcome: 'migrated', from: legacyId, section: legacy };
    }
  }
  return { outcome: 'absent' };
}

// Provider-block carry (#16853): the §0 switchboard pattern applied to
// provider blocks themselves. A provider added to the tracked default
// never reached the running server, because the server resolves providers
// from the overlay layer and this script only refreshed providers the
// overlay already had. The carry copies a missing provider's block from
// the tracked default into the overlay verbatim. Providers the overlay
// already has are never carried — their local edits are theirs, and the
// model-refresh steps below own their contents. The rename-managed ids
// (LEGACY_PROVIDER_IDS targets and their legacy spellings) are excluded:
// resolveTargetProvider owns those sections, and carrying a legacy block
// would resurrect a retired id beside its replacement.
const PROVIDER_CARRY_EXCLUDED = new Set([
  ...Object.keys(LEGACY_PROVIDER_IDS),
  ...Object.values(LEGACY_PROVIDER_IDS).flat(),
]);

// Decide which provider blocks to carry. `overlayProviders` is the parsed
// overlay config's provider container (or undefined); `trackedDefaults` is
// the candidate list in resolution order (repo config first, then user
// config), each { source, blocks } with blocks mapping provider name ->
// { raw, indent } (the block's verbatim source text and its member indent
// in the source file). Returns [{ name, source, raw, indent }] in
// resolution order; the first candidate carrying a name wins it.
function planProviderCarry(overlayProviders, trackedDefaults) {
  const seen = new Set(Object.keys(overlayProviders || {}));
  const carried = [];
  for (const { source, blocks } of trackedDefaults) {
    for (const [name, block] of Object.entries(blocks || {})) {
      if (seen.has(name) || PROVIDER_CARRY_EXCLUDED.has(name)) continue;
      seen.add(name);
      carried.push({ name, source, raw: block.raw, indent: block.indent });
    }
  }
  return carried;
}

// New provider blocks (#16853): the tracked default is the deliberate
// configuration, but the running server resolves providers from the
// global layer (overlay + user config) only, and sync historically
// refreshed the models of providers the overlay already had - a provider
// block added to the tracked default therefore never became usable.
// Plan the carry of every tracked provider the overlay lacks, in
// tracked-default resolution order (repo config first, then user config;
// the first definition of a name wins). A provider the switchboard
// disables is never carried: _antigravity in particular stays out of
// this path entirely - its overlay section is owned by the rename
// migration above and the catalog sync in run(). A block that is not an
// object is a shape error in the tracked default: reported as malformed
// and never carried.
function planProviderCarries(trackedDefaults, overlayProvider, disabledIds) {
  const disabled = new Set(disabledIds);
  const firstBlock = new Map();
  const malformed = new Set();
  for (const providers of trackedDefaults) {
    for (const [name, block] of Object.entries(providers)) {
      if (firstBlock.has(name) || malformed.has(name)) continue;
      if (block === null || typeof block !== 'object' || Array.isArray(block)) {
        malformed.add(name);
      } else {
        firstBlock.set(name, block);
      }
    }
  }
  const carries = [];
  const skippedDisabled = [];
  for (const [name, block] of firstBlock) {
    if (overlayProvider && Object.prototype.hasOwnProperty.call(overlayProvider, name)) continue;
    if (disabled.has(name)) {
      skippedDisabled.push(name);
      continue;
    }
    carries.push({ name, block });
  }
  return { carries, skippedDisabled, skippedMalformed: [...malformed] };
}

// Order-insensitive deep equality for the plain JSON values a model
// entry is made of (objects, arrays, scalars). Key order in the parsed
// config follows the file, while the desired state is built in code —
// a key-order difference is not drift and must not cause write churn.
function jsonValueEqual(a, b) {
  if (a === b) return true;
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  const aKeys = Object.keys(a);
  const bKeys = Object.keys(b);
  if (aKeys.length !== bKeys.length) return false;
  return aKeys.every((key) => Object.prototype.hasOwnProperty.call(b, key) && jsonValueEqual(a[key], b[key]));
}

// Plan the reconciliation of one existing model entry against its
// desired state (#1799). Returns one update per drifted key: the full
// desired `limit` whenever `context` OR `output` differs from the
// desired limits (or the limit is missing), and the desired `variants`
// whenever they differ from the variants built from the current effort
// set. An already-correct entry plans no updates, so a converged sync
// records no edits. A desired empty variants set plans nothing: the
// sync never strips variants it did not build.
function planModelReconciliation(existing, limits, variants) {
  const updates = [];
  if (Object.keys(variants).length > 0 && !jsonValueEqual(existing.variants, variants)) {
    updates.push({ key: 'variants', value: variants });
  }
  if (!existing.limit || existing.limit.context !== limits.context || existing.limit.output !== limits.output) {
    updates.push({ key: 'limit', value: limits });
  }
  return updates;
}

// -----------------------------------------------------------------------------
// Main Sync Runner
// -----------------------------------------------------------------------------
async function run() {
  const modelsDev = await fetchModelsDev();
  const agyModels = await discoverAntigravityModels();
  const policy = loadPolicy();

  if (!fs.existsSync(OPENCODE_CONFIG_PATH)) {
    console.error(`[sync-models] Error: ${OPENCODE_CONFIG_PATH} does not exist!`);
    process.exit(1);
  }

  const origConfigText = fs.readFileSync(OPENCODE_CONFIG_PATH, 'utf-8');
  let config;
  try {
    config = parseJsonc(origConfigText);
    validateConfigShape(config, OPENCODE_CONFIG_PATH);
  } catch (err) {
    console.error(`[sync-models] Error parsing ${OPENCODE_CONFIG_PATH}: ${err.message}`);
    process.exit(1);
  }

  let totalAdded = 0;
  let totalUpdated = 0;
  let totalRemoved = 0;
  const skippedProviders = [];
  const carriedProviders = [];
  // Every change is recorded here and applied to the text at the end, so the
  // file keeps its comments and formatting.
  const edits = [];

  // 0. Carry the provider switchboard (#16565): disabled_providers is
  // deliberate configuration that lives in the tracked default, but the
  // server layers this overlay via OPENCODE_CONFIG and an overlay that
  // lacks the list leaves every built-in provider enabled - including the
  // meta provider, the pay-as-you-go API-key door Drew ordered disabled.
  // Mirror the tracked default list into the overlay on every run: repo
  // config first (this checkout), then the deployed user config - the
  // same order OPENCODE_CONFIG_PATH itself resolves in.
  let disabledProvidersChanged = false;
  let authoritativeDisabled = null;
  {
    let authoritative = null;
    for (const candidate of [REPO_CONFIG_PATH, USER_CONFIG_PATH]) {
      if (candidate === OPENCODE_CONFIG_PATH) continue;
      try {
        const parsed = parseJsonc(fs.readFileSync(candidate, "utf-8"));
        if (Array.isArray(parsed.disabled_providers)) {
          authoritative = parsed.disabled_providers.filter(
            (id) => typeof id === "string",
          );
          break;
        }
      } catch {
        // Unreadable or unparseable candidate: try the next one. A read
        // failure is never an empty list - that would re-enable doors.
      }
    }
    if (authoritative === null) {
      console.warn(
        "[sync-models] ! No disabled_providers found in the tracked default (repo or user config) - leaving the overlay list untouched.",
      );
    } else if (
      !jsonValueEqual(config.disabled_providers ?? null, authoritative)
    ) {
      edits.push({ set: ["disabled_providers"], value: authoritative });
      disabledProvidersChanged = true;
      console.log(
        `[sync-models] disabled_providers: mirroring the tracked default (${authoritative.length} providers) into the overlay.`,
      );
    }
    authoritativeDisabled = authoritative;
  }

  // 0b. Carry provider blocks the overlay lacks (#16853): a provider added
  // to the tracked default (PR #16825's antigravity-acp) never became
  // usable, because the server resolves providers from this overlay layer
  // and the steps below only refresh providers the overlay already has.
  // Same resolution order as §0 — repo config first, then the deployed
  // user config. The block is carried verbatim (comments included) and
  // the carry is named in the run log; a provider the overlay already
  // has is never overwritten (planProviderCarry). Merge reconciliation
  // (PR #16906): main landed its own §0.5 carry for this issue while
  // this PR was open; this step is the single operative carry — it
  // keeps the verbatim raw insertion and adopts §0.5's exclusions
  // (switchboard-disabled providers are never carried, non-object
  // blocks are reported malformed and skipped). planProviderCarries
  // remains above as the tested planning utility for the same rules.
  {
    // The switchboard's disabled providers are never carried: the union
    // of the tracked default's authoritative list (§0) and the overlay's
    // own list, the same exclusion main's §0.5 plan applied.
    const disabledIds = new Set([
      ...(authoritativeDisabled ?? []),
      ...(Array.isArray(config.disabled_providers) ? config.disabled_providers : []),
    ]);
    const trackedDefaults = [];
    let sawTrackedProviders = false;
    for (const [source, candidate] of [
      ["repo", REPO_CONFIG_PATH],
      ["user", USER_CONFIG_PATH],
    ]) {
      if (candidate === OPENCODE_CONFIG_PATH) continue;
      try {
        const candidateText = fs.readFileSync(candidate, "utf-8");
        const providerMember = parseJsoncTree(candidateText).members.find(
          (m) => m.key === "provider",
        );
        if (!providerMember || providerMember.value.type !== "object") {
          continue;
        }
        sawTrackedProviders = true;
        const blocks = {};
        for (const member of providerMember.value.members) {
          if (member.value.type !== "object") {
            console.warn(
              `[sync-models] ! Ignoring provider '${member.key}' in the tracked default: block is not an object.`,
            );
            continue;
          }
          if (disabledIds.has(member.key)) {
            console.log(
              `[sync-models] provider '${member.key}': present in the tracked default but disabled - not carried into the overlay.`,
            );
            continue;
          }
          defineValue(blocks, member.key, {
            raw: candidateText.slice(member.value.start, member.value.end),
            indent: lineIndent(candidateText, member.keyStart),
          });
        }
        trackedDefaults.push({ source, blocks });
      } catch {
        // Unreadable or unparseable candidate: try the next one, as in §0.
      }
    }
    if (!sawTrackedProviders) {
      console.warn(
        "[sync-models] ! No provider section found in the tracked default (repo or user config) - no provider blocks to carry.",
      );
    }
    for (const carry of planProviderCarry(config.provider, trackedDefaults)) {
      config.provider = config.provider || {};
      defineValue(config.provider, carry.name, parseJsonc(carry.raw));
      edits.push({
        setRaw: ["provider", carry.name],
        raw: carry.raw,
        indent: carry.indent,
      });
      carriedProviders.push(carry.name);
      console.log(
        `[sync-models] + Carried provider '${carry.name}' from the tracked default (${carry.source} config): carried verbatim into the overlay (#16853).`,
      );
    }
  }

  // 1. Sync _antigravity (the CLI-wire door; antigravity-agy &
  // antigravity-ls retired 2026-10-30 — see home/common/default.nix)
  if (agyModels.length > 0) {
    // Write local cache for proxies
    if (!DRY_RUN) {
      try {
        fs.mkdirSync(path.dirname(GEMINI_CACHE_PATH), { recursive: true });
        fs.writeFileSync(GEMINI_CACHE_PATH, JSON.stringify({
          updatedAt: new Date().toISOString(),
          models: agyModels
        }, null, 2));
        console.log(`[sync-models] Saved Antigravity models cache to ${GEMINI_CACHE_PATH}`);
      } catch {}
    }

    // Group models by base name (matching longest suffix first)
    const effortSuffixes = ['-extra-low', '-xhigh', '-medium', '-high', '-low', '-extra'];
    const grouped = {};

    for (const m of agyModels) {
      let baseId = m.id;
      let effort = null;
      for (const eff of effortSuffixes) {
        if (baseId.endsWith(eff)) {
          effort = eff.slice(1);
          baseId = baseId.slice(0, -eff.length);
          break;
        }
      }
      // Antigravity labels the xhigh tier "Extra" in some catalog
      // spellings (-extra ids, "(Extra)" names); the fleet's variant
      // name for that tier is xhigh.
      if (effort === 'extra') effort = 'xhigh';
      if (!grouped[baseId]) {
        defineValue(grouped, baseId, {
          baseId,
          name: m.name.replace(/\s*\((Low|Medium|High|XHigh|Extra-Low|Extra)\)$/i, ''),
          efforts: new Set(),
          variants: {}
        });
      }
      if (effort) {
        grouped[baseId].efforts.add(effort);
      }
    }

    const defaultLimits = (id) => {
      if (id.includes('claude')) return { context: 1000000, output: 64000 };
      if (id.includes('gpt-oss')) return { context: 131072, output: 16384 };
      return { context: 1048576, output: 65536 };
    };

    for (const targetProvider of ['_antigravity']) {
      const resolution = resolveTargetProvider(config, targetProvider);
      if (resolution.outcome === 'absent') {
        skippedProviders.push(targetProvider);
        console.warn(
          `[sync-models] ! Skipping ${targetProvider}: no section in the runtime overlay and no legacy section to migrate - provider NOT in sync (#7333)`,
        );
        continue;
      }
      if (resolution.outcome === 'migrated') {
        console.log(
          `[sync-models] ! Migrated provider section '${resolution.from}' -> '${targetProvider}' (renamed provider; its catalog was orphaned under the legacy id, #7333)`,
        );
        edits.push({ set: ['provider', targetProvider], value: resolution.section });
        edits.push({ remove: ['provider', resolution.from] });
        totalUpdated++;
      }
      const prov = config.provider[targetProvider];
      prov.models = prov.models || {};
      const modelsPath = ['provider', targetProvider, 'models'];

      // A provider with a policy carries only what the policy allows.
      const providerPolicy = policy.providers?.[targetProvider];
      const allowed = providerPolicy
        ? allowedModelIds(policy, providerPolicy, [...new Set([...Object.keys(grouped), ...Object.keys(prov.models)])])
        : null;
      if (allowed) {
        for (const id of Object.keys(prov.models)) {
          if (allowed.has(id)) continue;
          console.log(`[sync-models] - Removing ${targetProvider}/${id} (not in its policy)`);
          delete prov.models[id];
          edits.push({ remove: [...modelsPath, id] });
          totalRemoved++;
        }
      }

      for (const [baseId, info] of Object.entries(grouped)) {
        if (allowed && !allowed.has(baseId)) continue;
        const limits = defaultLimits(baseId);
        const variants = {};
        for (const eff of Array.from(info.efforts).sort()) {
          variants[eff] = { options: { reasoning_effort: eff } };
        }

        const modelEntry = {
          name: `${info.name} (${targetProvider === 'antigravity-ls' ? 'Direct LS' : targetProvider === 'antigravity-agy' ? 'agy' : 'direct'})`,
          limit: limits
        };
        if (Object.keys(variants).length > 0) {
          modelEntry.variants = variants;
        }

        if (!prov.models[baseId]) {
          console.log(`[sync-models] + Adding ${targetProvider}/${baseId}`);
          defineValue(prov.models, baseId, modelEntry);
          edits.push({ set: [...modelsPath, baseId], value: modelEntry });
          totalAdded++;
        } else {
          const updates = planModelReconciliation(prov.models[baseId], limits, variants);
          for (const update of updates) {
            prov.models[baseId][update.key] = update.value;
            edits.push({ set: [...modelsPath, baseId, update.key], value: update.value });
          }
          if (updates.length > 0) {
            if (VERBOSE) console.log(`[sync-models] ~ Updated ${targetProvider}/${baseId}`);
            totalUpdated++;
          }
        }
      }
    }
  }

  // 2. openai-codex: retired 2026-11-03 -- the provider definition was
  // deleted (dead-provider retirement ordered by Drew) after its route
  // legs were re-seated onto openai-plan, so there is nothing to sync.

  // 3. Sync models.dev for cloud providers (openai; the google and
  // cloudflare-gateway syncs were retired 2026-11-03 with their provider definitions)
  if (modelsDev) {
    // google: retired 2026-11-03 -- the provider definition was deleted
    // (dead-provider retirement ordered by Drew), so there is nothing to sync.

    // Sync OpenAI
    if (config.provider?.openai && modelsDev.openai?.models) {
      const oProv = config.provider.openai;
      oProv.models = oProv.models || {};
      for (const [mId, mSpec] of Object.entries(modelsDev.openai.models)) {
        if (!oProv.models[mId]) {
          const entry = {
            name: mSpec.name,
            limit: mSpec.limit || { context: 128000, output: 16384 }
          };
          if (mSpec.reasoning) {
            entry.variants = {
              low: { options: { reasoning_effort: 'low' } },
              medium: { options: { reasoning_effort: 'medium' } },
              high: { options: { reasoning_effort: 'high' } }
            };
          }
          if (VERBOSE) console.log(`[sync-models] + Adding openai/${mId}`);
          defineValue(oProv.models, mId, entry);
          edits.push({ set: ['provider', 'openai', 'models', mId], value: entry });
          totalAdded++;
        }
      }
    }

    // cloudflare-gateway: retired 2026-11-03 with its provider definition.
  }

  console.log(`[sync-models] Summary: ${totalAdded} models added, ${totalUpdated} models updated, ${totalRemoved} models removed.`);
  if (carriedProviders.length > 0) {
    console.log(`[sync-models] Provider blocks carried into the overlay: ${carriedProviders.join(', ')}.`);
  }

  if (skippedProviders.length > 0) {
    console.warn(
      `[sync-models] Providers skipped (section absent, no legacy section to migrate): ${skippedProviders.join(', ')} - NOT in sync.`,
    );
  }

  if (totalAdded === 0 && totalUpdated === 0 && totalRemoved === 0 && !disabledProvidersChanged && carriedProviders.length === 0) {
    if (skippedProviders.length > 0) {
      console.error('[sync-models] Failed: skipped providers above were not synced.');
      process.exit(2);
    }
    console.log('[sync-models] All providers are already up-to-date!');
    return;
  }

  let newText = origConfigText;
  for (const edit of edits) {
    newText = edit.remove
      ? removeJsoncPath(newText, edit.remove)
      : edit.setRaw
        ? setJsoncRawPath(newText, edit.setRaw, edit.raw, edit.indent)
        : setJsoncPath(newText, edit.set, edit.value);
  }
  // Refuse to write anything that no longer parses.
  parseJsoncTree(newText);
  parseJsonc(newText);

  if (DRY_RUN) {
    console.log('[sync-models] Dry run complete. No files written.');
    if (skippedProviders.length > 0) {
      console.error('[sync-models] Failed: skipped providers above were not synced.');
      process.exit(2);
    }
    return;
  }

  const backupPath = `${OPENCODE_CONFIG_PATH}.backup`;
  fs.writeFileSync(backupPath, origConfigText);
  console.log(`[sync-models] Created backup at ${backupPath}`);

  fs.writeFileSync(OPENCODE_CONFIG_PATH, newText);
  console.log(`[sync-models] Successfully updated ${OPENCODE_CONFIG_PATH}!`);

  try {
    execSync('opencode reload', { stdio: 'ignore', timeout: 5000 });
    console.log('[sync-models] Triggered opencode configuration reload.');
  } catch {
    // Ignored if OpenCode background service is not running
  }

  if (skippedProviders.length > 0) {
    console.error('[sync-models] Failed: skipped providers above were not synced.');
    process.exit(2);
  }
}

run().catch(err => {
  console.error('[sync-models] Fatal error:', err);
  process.exit(1);
});
