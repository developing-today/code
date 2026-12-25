import { spawn } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { StringDecoder } from 'node:string_decoder';
import {
  E2EAssertionError,
  MissingArtifactError,
  TimeoutError,
} from '../assertions.mjs';
import { buildToolchainEnv } from '../targets.mjs';

const MISSING_PUBLIC_API_CODES = new Set([
  'E0432', // unresolved import
  'E0433', // failed to resolve undeclared crate/module/type
  'E0412', // cannot find type in scope
  'E0425', // cannot find value/function in scope
  'E0599', // no method/associated item named ...
  'E0609', // no field ... on type
  'E0560', // struct has no field named ...
  'E0603', // private module/struct/function/constant
  'E0616', // field of struct is private
]);

/**
 * Detect the pinned Rust toolchain from `<repoRoot>/pkgs/id/rust-toolchain.toml`
 * (falling back to '1.99.1' per PROJECT.md).
 */
export function detectPinnedToolchain(repoRoot) {
  if (repoRoot) {
    const tcFile = path.join(repoRoot, 'pkgs', 'id', 'rust-toolchain.toml');
    if (fs.existsSync(tcFile)) {
      const content = fs.readFileSync(tcFile, 'utf8');
      const m = /^\s*channel\s*=\s*"([^"]+)"/m.exec(content);
      if (m && m[1]) return m[1].trim();
    }
  }
  return '1.99.1';
}

// ---------------------------------------------------------------------------
// Strict Zero-Dependency TOML Parser for `app.toml` Contracts
// ---------------------------------------------------------------------------

const FORBIDDEN_TOML_KEYS = new Set(['__proto__', 'constructor', 'prototype']);

function tomlError(lineNum, msg) {
  return new E2EAssertionError(`TOML parse error at line ${lineNum}: ${msg}`, {
    code: 'TOML_PARSE_ERROR',
    details: { line: lineNum },
  });
}

function isPlainTable(val) {
  return val !== null && typeof val === 'object' && !Array.isArray(val);
}

function stripTomlComment(line, lineNum) {
  let inDouble = false;
  let inSingle = false;
  let escaped = false;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (escaped) {
      escaped = false;
      continue;
    }
    if (inDouble && ch === '\\') {
      escaped = true;
      continue;
    }
    if (!inSingle && ch === '"') {
      inDouble = !inDouble;
    } else if (!inDouble && ch === "'") {
      inSingle = !inSingle;
    } else if (!inDouble && !inSingle && ch === '#') {
      return line.slice(0, i);
    }
  }
  if (escaped || inDouble || inSingle) {
    throw tomlError(lineNum, 'unclosed string literal');
  }
  return line;
}

function parseBasicString(s, lineNum) {
  if (s.length < 2 || !s.startsWith('"') || !s.endsWith('"')) {
    throw tomlError(lineNum, `unterminated or malformed basic string ${JSON.stringify(s)}`);
  }
  let escaped = false;
  for (let i = 1; i < s.length - 1; i++) {
    const ch = s[i];
    if (escaped) {
      escaped = false;
      continue;
    }
    if (ch === '\\') {
      escaped = true;
      continue;
    }
    if (ch === '"') {
      throw tomlError(lineNum, `unexpected characters after closing quote in ${JSON.stringify(s)}`);
    }
  }
  if (escaped) {
    throw tomlError(lineNum, `dangling escape in string ${JSON.stringify(s)}`);
  }
  try {
    return JSON.parse(s);
  } catch (err) {
    throw tomlError(lineNum, `invalid basic string ${JSON.stringify(s)}: ${err.message}`);
  }
}

function parseLiteralString(s, lineNum) {
  if (s.length < 2 || !s.startsWith("'") || !s.endsWith("'")) {
    throw tomlError(lineNum, `unterminated or malformed literal string ${JSON.stringify(s)}`);
  }
  const inner = s.slice(1, -1);
  if (inner.includes("'")) {
    throw tomlError(lineNum, `unexpected quote inside literal string ${JSON.stringify(s)}`);
  }
  return inner;
}

function parseTomlKeySegment(rawSeg, lineNum) {
  const s = rawSeg.trim();
  if (!s) {
    throw tomlError(lineNum, 'empty key segment');
  }
  let key;
  if (s.startsWith('"')) {
    key = parseBasicString(s, lineNum);
  } else if (s.startsWith("'")) {
    key = parseLiteralString(s, lineNum);
  } else if (/^[A-Za-z0-9_-]+$/.test(s)) {
    key = s;
  } else {
    throw tomlError(lineNum, `invalid bare key ${JSON.stringify(s)}`);
  }
  if (key.length === 0) {
    throw tomlError(lineNum, 'empty TOML key is not allowed');
  }
  if (FORBIDDEN_TOML_KEYS.has(key)) {
    throw tomlError(lineNum, `forbidden TOML key "${key}"`);
  }
  return key;
}

function splitDottedTomlKey(rawKey, lineNum) {
  const s = rawKey.trim();
  if (!s) {
    throw tomlError(lineNum, 'empty TOML key');
  }
  const parts = [];
  let cur = '';
  let inDouble = false;
  let inSingle = false;
  let escaped = false;

  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (escaped) {
      cur += ch;
      escaped = false;
      continue;
    }
    if (inDouble && ch === '\\') {
      cur += ch;
      escaped = true;
      continue;
    }
    if (!inSingle && ch === '"') {
      inDouble = !inDouble;
      cur += ch;
    } else if (!inDouble && ch === "'") {
      inSingle = !inSingle;
      cur += ch;
    } else if (!inDouble && !inSingle && ch === '.') {
      parts.push(cur);
      cur = '';
    } else {
      cur += ch;
    }
  }
  if (inDouble || inSingle || escaped) {
    throw tomlError(lineNum, `unclosed quoted key ${JSON.stringify(rawKey)}`);
  }
  parts.push(cur);
  return parts.map((p) => parseTomlKeySegment(p, lineNum));
}

function findTopLevelEquals(str) {
  let inDouble = false;
  let inSingle = false;
  let escaped = false;
  for (let i = 0; i < str.length; i++) {
    const ch = str[i];
    if (escaped) { escaped = false; continue; }
    if (inDouble && ch === '\\') { escaped = true; continue; }
    if (!inSingle && ch === '"') inDouble = !inDouble;
    else if (!inDouble && ch === "'") inSingle = !inSingle;
    else if (!inDouble && !inSingle && ch === '=') return i;
  }
  return -1;
}

function findMatchingDelimiter(str, openCh, closeCh, lineNum) {
  let inDouble = false;
  let inSingle = false;
  let escaped = false;
  let depth = 0;
  for (let i = 0; i < str.length; i++) {
    const ch = str[i];
    if (escaped) { escaped = false; continue; }
    if (inDouble && ch === '\\') { escaped = true; continue; }
    if (!inSingle && ch === '"') inDouble = !inDouble;
    else if (!inDouble && ch === "'") inSingle = !inSingle;
    else if (!inDouble && !inSingle) {
      if (ch === openCh) depth += 1;
      else if (ch === closeCh) {
        depth -= 1;
        if (depth === 0) return i;
        if (depth < 0) throw tomlError(lineNum, `unmatched "${closeCh}"`);
      }
    }
  }
  throw tomlError(lineNum, `unclosed "${openCh}"`);
}

function splitTopLevelCommasStrict(str, lineNum, { allowTrailingComma = true } = {}) {
  const parts = [];
  let cur = '';
  let inDouble = false;
  let inSingle = false;
  let escaped = false;
  let depthBracket = 0;
  let depthBrace = 0;
  let sawComma = false;

  for (let i = 0; i < str.length; i++) {
    const ch = str[i];
    if (escaped) {
      cur += ch;
      escaped = false;
      continue;
    }
    if (inDouble && ch === '\\') {
      cur += ch;
      escaped = true;
      continue;
    }
    if (!inSingle && ch === '"') inDouble = !inDouble;
    else if (!inDouble && ch === "'") inSingle = !inSingle;
    else if (!inDouble && !inSingle) {
      if (ch === '[') depthBracket += 1;
      else if (ch === ']') depthBracket -= 1;
      else if (ch === '{') depthBrace += 1;
      else if (ch === '}') depthBrace -= 1;
      else if (ch === ',' && depthBracket === 0 && depthBrace === 0) {
        if (!cur.trim()) {
          throw tomlError(lineNum, 'unexpected empty element before ","');
        }
        parts.push(cur.trim());
        cur = '';
        sawComma = true;
        continue;
      }
      if (depthBracket < 0 || depthBrace < 0) {
        throw tomlError(lineNum, 'unbalanced brackets or braces');
      }
    }
    cur += ch;
  }
  if (inDouble || inSingle || escaped || depthBracket !== 0 || depthBrace !== 0) {
    throw tomlError(lineNum, 'unterminated value inside array or inline table');
  }
  if (cur.trim()) {
    parts.push(cur.trim());
  } else if (sawComma && !allowTrailingComma) {
    throw tomlError(lineNum, 'trailing comma is not allowed in inline table');
  }
  return parts;
}

function assignTomlKey(tableObj, segments, value, lineNum) {
  let ptr = tableObj;
  for (let i = 0; i < segments.length - 1; i++) {
    const seg = segments[i];
    if (!Object.hasOwn(ptr, seg)) {
      ptr[seg] = Object.create(null);
    } else if (!isPlainTable(ptr[seg])) {
      throw tomlError(lineNum, `cannot assign dotted key under non-table key "${seg}"`);
    }
    ptr = ptr[seg];
  }
  const lastSeg = segments[segments.length - 1];
  if (Object.hasOwn(ptr, lastSeg)) {
    throw tomlError(lineNum, `duplicate TOML key "${segments.join('.')}"`);
  }
  ptr[lastSeg] = value;
}

function parseTomlValue(raw, lineNum) {
  const s = raw.trim();
  if (!s) {
    throw tomlError(lineNum, 'missing value');
  }
  if (s === 'true') return true;
  if (s === 'false') return false;
  if (s.startsWith('"')) {
    return parseBasicString(s, lineNum);
  }
  if (s.startsWith("'")) {
    return parseLiteralString(s, lineNum);
  }
  if (/^[+-]?(?:0|[1-9](?:_?\d)*)$/.test(s)) {
    return Number(s.replace(/_/g, ''));
  }
  if (/^[+-]?(?:0|[1-9](?:_?\d)*)\.\d(?:_?\d)*(?:[eE][+-]?\d(?:_?\d)*)?$/.test(s)) {
    return Number(s.replace(/_/g, ''));
  }
  if (s.startsWith('[')) {
    const closeIdx = findMatchingDelimiter(s, '[', ']', lineNum);
    if (closeIdx !== s.length - 1) {
      throw tomlError(lineNum, `unexpected trailing tokens after array in ${JSON.stringify(s)}`);
    }
    const inner = s.slice(1, -1).trim();
    if (!inner) return [];
    return splitTopLevelCommasStrict(inner, lineNum, { allowTrailingComma: true })
      .map((item) => parseTomlValue(item, lineNum));
  }
  if (s.startsWith('{')) {
    const closeIdx = findMatchingDelimiter(s, '{', '}', lineNum);
    if (closeIdx !== s.length - 1) {
      throw tomlError(lineNum, `unexpected trailing tokens after inline table in ${JSON.stringify(s)}`);
    }
    const inner = s.slice(1, -1).trim();
    const obj = Object.create(null);
    if (!inner) return obj;
    for (const entry of splitTopLevelCommasStrict(inner, lineNum, { allowTrailingComma: false })) {
      const eq = findTopLevelEquals(entry);
      if (eq === -1) {
        throw tomlError(lineNum, `invalid inline table entry ${JSON.stringify(entry)}`);
      }
      const keySegs = splitDottedTomlKey(entry.slice(0, eq), lineNum);
      const val = parseTomlValue(entry.slice(eq + 1), lineNum);
      assignTomlKey(obj, keySegs, val, lineNum);
    }
    return obj;
  }
  throw tomlError(lineNum, `invalid TOML value ${JSON.stringify(s)}`);
}

function countUnquotedBrackets(str) {
  let delta = 0;
  let inDouble = false;
  let inSingle = false;
  let escaped = false;
  for (let i = 0; i < str.length; i++) {
    const ch = str[i];
    if (escaped) { escaped = false; continue; }
    if (inDouble && ch === '\\') { escaped = true; continue; }
    if (!inSingle && ch === '"') inDouble = !inDouble;
    else if (!inDouble && ch === "'") inSingle = !inSingle;
    else if (!inDouble && !inSingle) {
      if (ch === '[') delta += 1;
      else if (ch === ']') delta -= 1;
    }
  }
  return delta;
}

/**
 * Strictly parse an `app.toml` document into a null-prototype nested JS object
 * (zero external deps, immune to prototype pollution, rejects malformed TOML).
 */
export function parseAppToml(tomlStr) {
  if (typeof tomlStr !== 'string') {
    throw tomlError(1, `expected TOML string, got ${typeof tomlStr}`);
  }
  const root = Object.create(null);
  const explicitTables = new Set();
  let current = root;
  const rawLines = tomlStr.replace(/\r\n/g, '\n').split('\n');

  let i = 0;
  while (i < rawLines.length) {
    const lineNum = i + 1;
    const cleaned = stripTomlComment(rawLines[i], lineNum).trim();
    i += 1;
    if (!cleaned) continue;

    // Table header `[section]` or `[a.b]` (reject `[[...]]` and unclosed `[...`)
    if (cleaned.startsWith('[')) {
      if (cleaned.startsWith('[[')) {
        throw tomlError(lineNum, `unsupported array-of-tables syntax "${cleaned}"`);
      }
      if (!cleaned.endsWith(']')) {
        throw tomlError(lineNum, `unclosed table header "${cleaned}"`);
      }
      const headerBody = cleaned.slice(1, -1);
      // Ensure no unquoted nested brackets inside table header
      let inDouble = false;
      let inSingle = false;
      let escaped = false;
      for (let j = 0; j < headerBody.length; j++) {
        const ch = headerBody[j];
        if (escaped) { escaped = false; continue; }
        if (inDouble && ch === '\\') { escaped = true; continue; }
        if (!inSingle && ch === '"') inDouble = !inDouble;
        else if (!inDouble && ch === "'") inSingle = !inSingle;
        else if (!inDouble && !inSingle && (ch === '[' || ch === ']')) {
          throw tomlError(lineNum, `invalid bracket in table header "${cleaned}"`);
        }
      }
      const segments = splitDottedTomlKey(headerBody, lineNum);
      const canonicalPath = segments.join('\0');
      if (explicitTables.has(canonicalPath)) {
        throw tomlError(lineNum, `duplicate table header [${segments.join('.')}]`);
      }
      let ptr = root;
      for (const seg of segments) {
        if (!Object.hasOwn(ptr, seg)) {
          ptr[seg] = Object.create(null);
        } else if (!isPlainTable(ptr[seg])) {
          throw tomlError(lineNum, `cannot redefine non-table key "${seg}" as table [${segments.join('.')}]`);
        }
        ptr = ptr[seg];
      }
      explicitTables.add(canonicalPath);
      current = ptr;
      continue;
    }

    const eqIdx = findTopLevelEquals(cleaned);
    if (eqIdx === -1) {
      throw tomlError(lineNum, `expected key = value or [table], got ${JSON.stringify(cleaned)}`);
    }

    const keySegments = splitDottedTomlKey(cleaned.slice(0, eqIdx), lineNum);
    let valBuf = cleaned.slice(eqIdx + 1).trim();
    if (!valBuf) {
      throw tomlError(lineNum, `missing value for key "${keySegments.join('.')}"`);
    }

    // Handle multi-line arrays `[ ... \n ... ]`
    let bracketDepth = countUnquotedBrackets(valBuf);
    if (bracketDepth < 0) {
      throw tomlError(lineNum, 'unexpected closing "]"');
    }
    while (bracketDepth > 0 && i < rawLines.length) {
      const nextLineNum = i + 1;
      const nextCleaned = stripTomlComment(rawLines[i], nextLineNum).trim();
      i += 1;
      if (!nextCleaned) continue;
      valBuf += ` ${nextCleaned}`;
      bracketDepth += countUnquotedBrackets(nextCleaned);
      if (bracketDepth < 0) {
        throw tomlError(nextLineNum, 'unexpected closing "]"');
      }
    }
    if (bracketDepth !== 0) {
      throw tomlError(lineNum, `unclosed multiline array for key "${keySegments.join('.')}"`);
    }

    const parsedVal = parseTomlValue(valBuf, lineNum);
    assignTomlKey(current, keySegments, parsedVal, lineNum);
  }

  return root;
}

// ---------------------------------------------------------------------------
// Opaque-Box External Cargo Contract Probe
// ---------------------------------------------------------------------------

function normalizeCrateDeps(repoRoot, crateDeps, features) {
  const resolvedRepo = (typeof repoRoot === 'string' && repoRoot.trim().length > 0)
    ? path.resolve(repoRoot)
    : null;
  const resolveDepPath = (explicitPath, crateName) => {
    if (typeof explicitPath === 'string' && explicitPath.trim().length > 0) {
      return path.isAbsolute(explicitPath)
        ? explicitPath
        : path.resolve(resolvedRepo ?? process.cwd(), explicitPath);
    }
    if (!resolvedRepo) return null;
    return path.resolve(resolvedRepo, 'pkgs', 'id', 'crates', crateName);
  };

  const entries = [];
  const raw = crateDeps ?? {};

  if (Array.isArray(raw)) {
    for (const item of raw) {
      if (typeof item === 'string') {
        const depPath = resolveDepPath(null, item);
        const feat = Array.isArray(features) ? features : (features?.[item] ?? []);
        entries.push({ name: item, path: depPath, features: feat, defaultFeatures: true });
      } else if (item && typeof item === 'object') {
        const depPath = resolveDepPath(item.path, item.name);
        entries.push({
          name: item.name,
          path: depPath,
          features: item.features ?? (features?.[item.name] ?? []),
          defaultFeatures: item.defaultFeatures ?? true,
        });
      }
    }
    return entries;
  }

  for (const [name, spec] of Object.entries(raw)) {
    if (typeof spec === 'string') {
      entries.push({
        name,
        path: resolveDepPath(spec, name),
        features: Array.isArray(features) ? features : (features?.[name] ?? []),
        defaultFeatures: true,
      });
    } else if (spec === true || spec === null || spec === undefined) {
      entries.push({
        name,
        path: resolveDepPath(null, name),
        features: Array.isArray(features) ? features : (features?.[name] ?? []),
        defaultFeatures: true,
      });
    } else if (typeof spec === 'object') {
      const depPath = resolveDepPath(spec.path, name);
      entries.push({
        name,
        path: depPath,
        features: spec.features ?? (Array.isArray(features) ? features : (features?.[name] ?? [])),
        defaultFeatures: spec.defaultFeatures ?? true,
      });
    }
  }
  return entries;
}

function formatCargoDepLine(dep) {
  const parts = [`path = ${JSON.stringify(dep.path)}`];
  if (dep.features && dep.features.length > 0) {
    parts.push(`features = [${dep.features.map((f) => JSON.stringify(f)).join(', ')}]`);
  }
  if (dep.defaultFeatures === false) {
    parts.push('default-features = false');
  }
  return `${dep.name} = { ${parts.join(', ')} }`;
}

/**
 * Compile and run an ephemeral external Rust crate depending on target workspace
 * crates strictly by public API (`path = ...`), NEVER mutating `repoRoot`.
 *
 * Deterministically classifies failures as:
 * - `MISSING_CRATE` (crate directory / Cargo.toml absent)
 * - `MISSING_PUBLIC_API` (rustc E0432/E0433/E0412/E0425/E0599/E0609/E0560/E0603/E0616)
 * - `COMPILE_ERROR` (other compilation failure)
 * - `ASSERTION_FAILED` (probe compiled and ran, exited non-zero)
 */
function safeDescribe(v) {
  if (v === null) return 'null';
  if (v === undefined) return 'undefined';
  if (typeof v === 'string') return v;
  if (typeof v === 'symbol') return v.toString();
  if (typeof v === 'number' || typeof v === 'boolean' || typeof v === 'bigint') return String(v);
  try {
    return String(v);
  } catch {
    return Object.prototype.toString.call(v);
  }
}

export async function runRustContractProbe(opts) {
  if (!opts || typeof opts !== 'object' || Array.isArray(opts)) {
    return {
      ok: false,
      failureKind: 'INVALID_OPTIONS',
      timedOut: false,
      exitCode: -1,
      rustcCodes: [],
      diagnostics: [],
      stdout: '',
      stderr: '',
      result: null,
      error: 'runRustContractProbe requires an options object',
    };
  }
  const {
    id = 'contract-probe',
    repoRoot = null,
    targetRepo = null,
    crateDeps = {},
    deps = null,
    features = {},
    mainRs = null,
    code = null,
    cacheDir = null,
    offline = true,
    timeoutMs = 120000,
  } = opts;

  if (typeof timeoutMs !== 'number' || !Number.isFinite(timeoutMs) || timeoutMs <= 0) {
    return {
      ok: false,
      failureKind: 'INVALID_OPTIONS',
      timedOut: false,
      exitCode: -1,
      rustcCodes: [],
      diagnostics: [],
      stdout: '',
      stderr: '',
      result: null,
      error: `runRustContractProbe requires a positive finite timeoutMs (got ${safeDescribe(timeoutMs)})`,
    };
  }

  const rawRepo = repoRoot ?? targetRepo;
  const effectiveRepo = (typeof rawRepo === 'string' && rawRepo.trim().length > 0)
    ? path.resolve(rawRepo)
    : null;
  const sourceCode = mainRs ?? code;
  if (typeof sourceCode !== 'string' || !sourceCode) {
    throw new E2EAssertionError('runRustContractProbe requires string `mainRs` or `code`');
  }

  const normalizedDeps = normalizeCrateDeps(effectiveRepo, deps ?? crateDeps, features);
  const missingCrates = [];
  for (const dep of normalizedDeps) {
    if (!dep.path || !fs.existsSync(path.join(dep.path, 'Cargo.toml'))) {
      missingCrates.push({ name: dep.name, path: dep.path });
    }
  }
  if (missingCrates.length > 0) {
    return {
      ok: false,
      failureKind: 'MISSING_CRATE',
      timedOut: false,
      missingCrates,
      rustcCodes: [],
      diagnostics: [],
      stdout: '',
      stderr: '',
      result: null,
      error: `Missing Rust crate(s): ${missingCrates.map((c) => `${c.name} (${c.path})`).join(', ')}`,
    };
  }

  const baseCache = cacheDir || path.join(os.tmpdir(), 'id-e2e-rust-cache');
  const sharedTargetDir = path.join(baseCache, 'target');
  fs.mkdirSync(sharedTargetDir, { recursive: true });

  const cargoToml = [
    '[workspace]',
    '',
    '[package]',
    'name = "e2e_contract_probe"',
    'version = "0.1.0"',
    'edition = "2021"',
    '',
    '[profile.dev]',
    'debug = 0',
    'incremental = false',
    '',
    '[dependencies]',
    ...normalizedDeps.map(formatCargoDepLine),
    '',
  ].join('\n');

  const hash = crypto
    .createHash('sha256')
    .update(cargoToml)
    .update('\0')
    .update(sourceCode)
    .digest('hex')
    .slice(0, 12);

  const safeId = (typeof id === 'string' && id.trim() ? id : 'contract-probe').replace(/[^a-zA-Z0-9_-]/g, '_');
  const probeDir = path.join(baseCache, 'probes', `${safeId}-${hash}`);
  const srcDir = path.join(probeDir, 'src');
  fs.mkdirSync(srcDir, { recursive: true });
  fs.writeFileSync(path.join(probeDir, 'Cargo.toml'), cargoToml, 'utf8');
  fs.writeFileSync(path.join(srcDir, 'main.rs'), sourceCode, 'utf8');

  // Copy target workspace Cargo.lock if present so `--offline` resolves pinned crates.io versions
  if (effectiveRepo) {
    const repoLock = path.join(effectiveRepo, 'pkgs', 'id', 'Cargo.lock');
    if (fs.existsSync(repoLock)) {
      fs.copyFileSync(repoLock, path.join(probeDir, 'Cargo.lock'));
    }
  }

  const toolchain = detectPinnedToolchain(effectiveRepo);
  const env = buildToolchainEnv({
    RUSTUP_TOOLCHAIN: toolchain,
    CARGO_TARGET_DIR: sharedTargetDir,
    CARGO_INCREMENTAL: '0',
  });

  const runDetachedWithTimeout = (cmd, args) => new Promise((resolve, reject) => {
    const child = spawn(cmd, args, {
      cwd: probeDir,
      env,
      stdio: ['ignore', 'pipe', 'pipe'],
      detached: true,
    });
    const killGroup = (sig) => {
      try {
        if (child.pid) process.kill(-child.pid, sig);
      } catch {
        try { child.kill(sig); } catch { /* ignore */ }
      }
    };
    const outChunks = [];
    const errChunks = [];
    let timedOut = false;
    let settled = false;

    child.stdout.on('data', (c) => outChunks.push(c));
    child.stderr.on('data', (c) => errChunks.push(c));

    const timer = setTimeout(() => {
      timedOut = true;
      killGroup('SIGKILL');
    }, timeoutMs);

    const finish = (err, res) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (timedOut) {
        // Re-signal the entire detached process group on close so SIGTERM-ignoring
        // null-stdio grandchildren can never survive after the direct child exits.
        killGroup('SIGKILL');
      }
      if (err) reject(err);
      else resolve(res);
    };

    child.on('error', (err) => {
      finish(err, null);
    });

    child.on('close', (exitCode) => {
      finish(null, {
        exitCode,
        timedOut,
        stdout: Buffer.concat(outChunks).toString('utf8'),
        stderr: Buffer.concat(errChunks).toString('utf8'),
      });
    });
  });

  const buildArgs = ['build', '--message-format=json'];
  if (offline) buildArgs.push('--offline');

  const buildResult = await runDetachedWithTimeout('cargo', buildArgs);

  if (buildResult.timedOut) {
    return {
      ok: false,
      failureKind: 'TIMEOUT',
      timedOut: true,
      exitCode: buildResult.exitCode ?? null,
      rustcCodes: [],
      diagnostics: [],
      stdout: buildResult.stdout,
      stderr: buildResult.stderr,
      result: null,
      error: `cargo build timed out after ${timeoutMs}ms`,
    };
  }

  let executablePath = null;
  const rustcCodes = [];
  const diagnostics = [];

  for (const line of buildResult.stdout.split('\n')) {
    const trimmed = line.trim();
    if (!trimmed.startsWith('{')) continue;
    let msg;
    try {
      msg = JSON.parse(trimmed);
    } catch {
      continue;
    }
    if (msg.reason === 'compiler-artifact' && msg.executable && msg.target?.name === 'e2e_contract_probe') {
      executablePath = msg.executable;
    } else if (msg.reason === 'compiler-message' && msg.message?.level === 'error') {
      const code = msg.message.code?.code ?? null;
      if (code) rustcCodes.push(code);
      diagnostics.push(msg.message.rendered || msg.message.message);
    }
  }

  if (buildResult.exitCode !== 0 || !executablePath) {
    const isMissingApi = rustcCodes.some((c) => MISSING_PUBLIC_API_CODES.has(c));
    const failureKind = isMissingApi ? 'MISSING_PUBLIC_API' : 'COMPILE_ERROR';
    return {
      ok: false,
      failureKind,
      timedOut: false,
      exitCode: buildResult.exitCode,
      rustcCodes,
      diagnostics,
      stdout: buildResult.stdout,
      stderr: buildResult.stderr,
      result: null,
      error: diagnostics[0] || buildResult.stderr.trim() || `cargo build failed with exit code ${buildResult.exitCode}`,
    };
  }

  // Run the compiled contract probe binary
  const runOutcome = await runDetachedWithTimeout(executablePath, []);

  if (runOutcome.timedOut) {
    return {
      ok: false,
      failureKind: 'TIMEOUT',
      timedOut: true,
      exitCode: runOutcome.exitCode ?? null,
      rustcCodes: [],
      diagnostics: [],
      stdout: runOutcome.stdout,
      stderr: runOutcome.stderr,
      result: null,
      error: `Rust probe binary timed out after ${timeoutMs}ms`,
    };
  }

  let parsedResult = null;
  for (const line of runOutcome.stdout.split('\n')) {
    if (line.startsWith('__PROBE_RESULT__:')) {
      try {
        parsedResult = JSON.parse(line.slice('__PROBE_RESULT__:'.length));
      } catch {
        parsedResult = line.slice('__PROBE_RESULT__:'.length);
      }
    }
  }

  if (runOutcome.exitCode !== 0) {
    return {
      ok: false,
      failureKind: 'ASSERTION_FAILED',
      timedOut: false,
      exitCode: runOutcome.exitCode,
      rustcCodes: [],
      diagnostics: [],
      stdout: runOutcome.stdout,
      stderr: runOutcome.stderr,
      result: parsedResult,
      error: runOutcome.stderr.trim() || runOutcome.stdout.trim() || `Probe exited with code ${runOutcome.exitCode}`,
    };
  }

  return {
    ok: true,
    failureKind: null,
    timedOut: false,
    exitCode: 0,
    rustcCodes: [],
    diagnostics: [],
    stdout: runOutcome.stdout,
    stderr: runOutcome.stderr,
    result: parsedResult,
    error: null,
  };
}

/**
 * Run `cargo test` inside `<repoRoot>/pkgs/id` using the pinned Rust toolchain.
 */
export async function runCargoTest(opts) {
  const {
    repoRoot = null,
    targetRepo = null,
    pkg = null,
    testFilter = null,
    testName = null,
    testTarget = null,
    features = [],
    offline = true,
    targetDir = null,
    timeoutMs = 120000,
  } = (opts && typeof opts === 'object' && !Array.isArray(opts)) ? opts : {};

  const effectiveRepo = repoRoot ?? targetRepo;
  const workspaceDir = typeof effectiveRepo === 'string' && effectiveRepo.trim()
    ? path.join(effectiveRepo, 'pkgs', 'id')
    : null;
  if (!workspaceDir || !fs.existsSync(path.join(workspaceDir, 'Cargo.toml'))) {
    return {
      ok: false,
      failureKind: 'MISSING_CRATE',
      timedOut: false,
      exitCode: -1,
      stdout: '',
      stderr: '',
      error: `Missing Cargo workspace at ${workspaceDir}`,
    };
  }

  const args = ['test'];
  if (offline) args.push('--offline');
  if (fs.existsSync(path.join(workspaceDir, 'Cargo.lock'))) args.push('--locked');
  if (pkg) args.push('-p', pkg);
  if (testTarget) args.push('--test', testTarget);
  if (Array.isArray(features) && features.length > 0) args.push('--features', features.join(','));
  const filter = testFilter ?? testName;
  if (filter) args.push(filter);

  const toolchain = detectPinnedToolchain(effectiveRepo);
  // ALWAYS route Cargo build artifacts to an external temp cache so cargo test
  // NEVER writes into `<target-repo>/pkgs/id/target/`!
  const effectiveTargetDir = targetDir
    ? path.resolve(targetDir)
    : path.join(os.tmpdir(), 'e2e-cargo-target-cache');
  fs.mkdirSync(effectiveTargetDir, { recursive: true });
  const env = buildToolchainEnv({
    RUSTUP_TOOLCHAIN: toolchain,
    CARGO_TARGET_DIR: effectiveTargetDir,
    CARGO_INCREMENTAL: '0',
  });

  const outcome = await new Promise((resolve) => {
    const child = spawn('cargo', args, {
      cwd: workspaceDir,
      env,
      stdio: ['ignore', 'pipe', 'pipe'],
      detached: true,
    });
    const killGroup = (sig) => {
      try {
        if (child.pid) process.kill(-child.pid, sig);
      } catch {
        try { child.kill(sig); } catch { /* ignore */ }
      }
    };

    const outChunks = [];
    const errChunks = [];
    let timedOut = false;
    let settled = false;

    child.stdout.on('data', (c) => outChunks.push(c));
    child.stderr.on('data', (c) => errChunks.push(c));

    const timer = setTimeout(() => {
      timedOut = true;
      killGroup('SIGKILL');
    }, timeoutMs);

    const finish = (res) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (res.timedOut) {
        // Re-signal process group on close to eliminate any orphan test binary race
        killGroup('SIGKILL');
      }
      resolve(res);
    };

    child.on('error', (err) => {
      finish({
        exitCode: -1,
        timedOut,
        stdout: Buffer.concat(outChunks).toString('utf8'),
        stderr: Buffer.concat(errChunks).toString('utf8'),
        spawnError: err,
      });
    });

    child.on('close', (exitCode) => {
      finish({
        exitCode,
        timedOut,
        stdout: Buffer.concat(outChunks).toString('utf8'),
        stderr: Buffer.concat(errChunks).toString('utf8'),
        spawnError: null,
      });
    });
  });

  if (outcome.timedOut) {
    return {
      ok: false,
      failureKind: 'TIMEOUT',
      timedOut: true,
      exitCode: outcome.exitCode ?? null,
      stdout: outcome.stdout,
      stderr: outcome.stderr,
      error: `cargo test timed out after ${timeoutMs}ms`,
    };
  }

  if (outcome.spawnError) {
    return {
      ok: false,
      failureKind: 'SPAWN_ERROR',
      timedOut: false,
      exitCode: -1,
      stdout: outcome.stdout,
      stderr: outcome.stderr,
      error: outcome.spawnError.message || String(outcome.spawnError),
    };
  }

  if (outcome.exitCode !== 0) {
    return {
      ok: false,
      failureKind: 'ASSERTION_FAILED',
      timedOut: false,
      exitCode: outcome.exitCode ?? 1,
      stdout: outcome.stdout,
      stderr: outcome.stderr,
      error: (outcome.stderr || outcome.stdout || `cargo test exited with code ${outcome.exitCode}`).trim().slice(0, 1000),
    };
  }

  return {
    ok: true,
    failureKind: null,
    timedOut: false,
    exitCode: 0,
    stdout: outcome.stdout,
    stderr: outcome.stderr,
    error: null,
  };
}

/**
 * Spawn an isolated hermetic loopback `id serve` process in `dataDir` (or a fresh
 * `mktemp -d`), parsing exact stdout readiness lines for Web, World SSH, and C3
 * standalone protocol listeners (`html`, `gopher`, `gemini`, `telnet`), and
 * tearing down cleanly on `stop()`.
 */
export async function spawnIdServe({
  binaryPath,
  ephemeral = true,
  dataDir = null,
  bind = '127.0.0.1',
  env = {},
  appsDir = null,
  web = true,
  world = true,
  worldAdminToken = 'e2e-world-admin-token',
  worldModule = null,
  sshPort = 0,
  webPort = 0,
  htmlPort = null,
  gopherPort = null,
  geminiPort = null,
  telnetPort = null,
  telnetLineMode = false,
  telnetApp = null,
  stopSignal = 'SIGINT',
  extraArgs = [],
  timeoutMs = 20000,
  signal = null,
  onSpawn = null,
} = {}) {
  if (!binaryPath || !fs.existsSync(binaryPath)) {
    throw new MissingArtifactError('id binary', binaryPath);
  }
  if (signal?.aborted) {
    throw (signal.reason instanceof Error
      ? signal.reason
      : new E2EAssertionError(`id serve startup aborted: ${String(signal.reason ?? 'aborted')}`));
  }

  const ownsDataDir = !dataDir;
  const tmpBase = os.tmpdir().length <= 40 ? os.tmpdir() : '/tmp';
  const effectiveDataDir = ownsDataDir
    ? fs.mkdtempSync(path.join(tmpBase, 'id-e2e-serve-'))
    : path.resolve(dataDir);
  if (!ownsDataDir) {
    fs.mkdirSync(effectiveDataDir, { recursive: true });
  }

  const absAppsDir = appsDir ? path.resolve(appsDir) : null;
  const args = [
    '--data-dir', effectiveDataDir,
    'serve',
  ];
  if (ephemeral) {
    args.push('--ephemeral');
  }
  args.push(
    '--no-relay',
    '--no-gossip',
    '--no-mdns',
    '--bind', bind,
  );
  if (absAppsDir) {
    args.push('--apps-dir', absAppsDir);
  }
  if (web) {
    args.push('--web', '--port', String(webPort));
  }
  if (world) {
    args.push('--world', '--world-admin-token', worldAdminToken);
    if (sshPort !== null && sshPort !== undefined) {
      args.push('--world-ssh-port', String(sshPort));
    }
    if (worldModule) {
      args.push('--world-module', path.resolve(worldModule));
    }
  }
  if (htmlPort !== null && htmlPort !== undefined) {
    args.push('--html-port', String(htmlPort));
  }
  if (gopherPort !== null && gopherPort !== undefined) {
    args.push('--gopher-port', String(gopherPort));
  }
  if (geminiPort !== null && geminiPort !== undefined) {
    args.push('--gemini-port', String(geminiPort));
  }
  if (telnetPort !== null && telnetPort !== undefined) {
    args.push('--telnet-port', String(telnetPort));
  }
  if (telnetLineMode) {
    args.push('--telnet-line-mode');
  }
  if (telnetApp) {
    args.push('--telnet-app', String(telnetApp));
  }
  args.push(...extraArgs);

  const mergedEnv = { ...(env || {}) };
  if (absAppsDir && !mergedEnv.ID_APPS_DIR) {
    mergedEnv.ID_APPS_DIR = absAppsDir;
  }

  const child = spawn(binaryPath, args, {
    cwd: effectiveDataDir,
    env: buildToolchainEnv(mergedEnv),
    stdio: ['ignore', 'pipe', 'pipe'],
  });

  let stdoutAll = '';
  let stderrAll = '';
  let exited = false;
  const exitPromise = new Promise((resolve) => {
    const done = (code, exitSig) => {
      if (exited) return;
      exited = true;
      resolve({ code, signal: exitSig });
    };
    child.once('exit', (code, exitSig) => done(code, exitSig));
    child.once('error', () => done(null, null));
  });

  const killSync = () => {
    if (!exited) {
      try { child.kill('SIGKILL'); } catch { /* ignore */ }
    }
    if (ownsDataDir) {
      try { fs.rmSync(effectiveDataDir, { recursive: true, force: true }); } catch { /* ignore */ }
    }
  };

  let stopPromise = null;
  const stop = () => {
    if (stopPromise) return stopPromise;
    stopPromise = (async () => {
      if (!exited) {
        try { child.kill(stopSignal); } catch { /* ignore */ }
        const termTimer = setTimeout(() => {
          if (!exited && stopSignal !== 'SIGTERM') {
            try { child.kill('SIGTERM'); } catch { /* ignore */ }
          }
        }, 1500);
        const killTimer = setTimeout(() => {
          if (!exited) {
            try { child.kill('SIGKILL'); } catch { /* ignore */ }
          }
        }, 4000);
        try {
          await exitPromise;
        } finally {
          clearTimeout(termTimer);
          clearTimeout(killTimer);
        }
      }
      if (ownsDataDir) {
        await fs.promises.rm(effectiveDataDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
      }
    })();
    return stopPromise;
  };

  const onParentExit = () => {
    killSync();
  };
  process.once('exit', onParentExit);

  const info = {
    nodeId: null,
    webUrl: null,
    webPort: null,
    webLoopbackUrl: null,
    worldBrowserUrl: null,
    sshPort: null,
    sshHostKey: null,
    htmlUrl: null,
    htmlHost: null,
    htmlPort: null,
    gopherHost: null,
    gopherPort: null,
    geminiHost: null,
    geminiPort: null,
    geminiFingerprint: null,
    telnetHost: null,
    telnetPort: null,
  };

  const expectsWorldBrowser = Boolean(world && web);
  const expectsWorldSsh = Boolean(world && sshPort !== null && sshPort !== undefined);
  const expectsHtml = htmlPort !== null && htmlPort !== undefined;
  const expectsGopher = gopherPort !== null && gopherPort !== undefined;
  const expectsGemini = geminiPort !== null && geminiPort !== undefined;
  const expectsTelnet = telnetPort !== null && telnetPort !== undefined;
  const stdoutDecoder = new StringDecoder('utf8');
  let stdoutLineBuf = '';

  const normalizeHost = (raw) => (raw.startsWith('[') && raw.endsWith(']') ? raw.slice(1, -1) : raw);

  const parseReadinessLine = (rawLine) => {
    const trimmed = rawLine.trim();
    if (!trimmed) return;
    const mNode = /^node:\s+([0-9a-f]+)/.exec(trimmed);
    if (mNode) info.nodeId = mNode[1];
    const mWeb = /^web:\s+(https?:\/\/\S+)/.exec(trimmed);
    if (mWeb) {
      info.webUrl = mWeb[1];
      try {
        const u = new URL(mWeb[1]);
        const parsedPort = Number(u.port || (u.protocol === 'https:' ? 443 : 80));
        if (Number.isSafeInteger(parsedPort) && parsedPort > 0) {
          info.webPort = parsedPort;
        }
        if (bind === '127.0.0.1' && u.hostname === 'localhost' && info.webPort !== null) {
          info.webLoopbackUrl = `${u.protocol}//127.0.0.1:${info.webPort}`;
        } else {
          info.webLoopbackUrl = `${u.protocol}//${u.host}`;
        }
      } catch {
        info.webLoopbackUrl = mWeb[1].replace(/\/+$/, '');
      }
    }
    const mWorld = /^world:\s+browser\s+(https?:\/\/\S+)/.exec(trimmed);
    if (mWorld) info.worldBrowserUrl = mWorld[1];
    const mSsh = /^world ssh:\s+port\s+(\d+)/.exec(trimmed);
    if (mSsh) info.sshPort = Number(mSsh[1]);
    const mKey = /^world ssh host key:\s+(\S+)/.exec(trimmed);
    if (mKey) info.sshHostKey = mKey[1];

    const mHtml = /^platform html:\s+(https?:\/\/(\[[^\]]+\]|[^:\s]+):(\d+))/.exec(trimmed);
    if (mHtml) {
      info.htmlUrl = mHtml[1];
      info.htmlHost = normalizeHost(mHtml[2]);
      info.htmlPort = Number(mHtml[3]);
    }
    const mGopher = /^platform gopher:\s+gopher:\/\/(\[[^\]]+\]|[^:\s]+):(\d+)/.exec(trimmed);
    if (mGopher) {
      info.gopherHost = normalizeHost(mGopher[1]);
      info.gopherPort = Number(mGopher[2]);
    }
    const mGemini = /^platform gemini:\s+gemini:\/\/(\[[^\]]+\]|[^:\s]+):(\d+)/.exec(trimmed);
    if (mGemini) {
      info.geminiHost = normalizeHost(mGemini[1]);
      info.geminiPort = Number(mGemini[2]);
    }
    const mGeminiFp = /^platform gemini tls sha256:\s+([0-9a-f]{64})/.exec(trimmed);
    if (mGeminiFp) {
      info.geminiFingerprint = mGeminiFp[1];
    }
    const mTelnet = /^platform telnet:\s+telnet:\/\/(\[[^\]]+\]|[^:\s]+):(\d+)/.exec(trimmed);
    if (mTelnet) {
      info.telnetHost = normalizeHost(mTelnet[1]);
      info.telnetPort = Number(mTelnet[2]);
    }
  };

  try {
    if (typeof onSpawn === 'function') {
      onSpawn({
        pid: child.pid,
        process: child,
        dataDir: effectiveDataDir,
        killSync,
        stop,
      });
    }

    await new Promise((resolve, reject) => {
      let settled = false;
      let timer = null;

      const onError = (err) => {
        finish(reject, err);
      };
      const onExit = (code, exitSig) => {
        finish(
          reject,
          new E2EAssertionError(`id serve exited early with code ${code}${exitSig ? ` (${exitSig})` : ''}: ${stderrAll.slice(-500)}`),
        );
      };
      const onAbort = () => {
        killSync();
        const reason = signal?.reason instanceof Error
          ? signal.reason
          : new E2EAssertionError(`id serve startup aborted: ${String(signal?.reason ?? 'aborted')}`);
        finish(reject, reason);
      };

      function finish(fn, val) {
        if (settled) return;
        settled = true;
        if (timer) clearTimeout(timer);
        if (signal) signal.removeEventListener('abort', onAbort);
        child.removeListener('error', onError);
        child.removeListener('exit', onExit);
        fn(val);
      }

      timer = setTimeout(() => {
        finish(reject, new TimeoutError('id serve startup', timeoutMs, { stdout: stdoutAll, stderr: stderrAll, info }));
      }, timeoutMs);

      const checkReady = () => {
        if (settled) return;
        const nodeOk = Boolean(info.nodeId);
        const webOk = !web || Boolean(info.webUrl);
        const worldBrowserOk = !expectsWorldBrowser || Boolean(info.worldBrowserUrl);
        const sshOk = !expectsWorldSsh || (info.sshPort !== null && Boolean(info.sshHostKey));
        const htmlOk = !expectsHtml || (info.htmlPort !== null && Boolean(info.htmlUrl));
        const gopherOk = !expectsGopher || info.gopherPort !== null;
        const geminiOk = !expectsGemini || (info.geminiPort !== null && Boolean(info.geminiFingerprint));
        const telnetOk = !expectsTelnet || info.telnetPort !== null;
        if (nodeOk && webOk && worldBrowserOk && sshOk && htmlOk && gopherOk && geminiOk && telnetOk) {
          finish(resolve);
        }
      };

      child.stdout.on('data', (chunk) => {
        const text = stdoutDecoder.write(Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk));
        stdoutAll += text;
        stdoutLineBuf += text;
        const lines = stdoutLineBuf.split('\n');
        stdoutLineBuf = lines.pop() ?? '';
        for (const line of lines) {
          parseReadinessLine(line);
        }
        checkReady();
      });

      child.stdout.on('end', () => {
        const rem = stdoutDecoder.end();
        if (rem) {
          stdoutAll += rem;
          stdoutLineBuf += rem;
        }
        if (stdoutLineBuf) {
          parseReadinessLine(stdoutLineBuf);
          stdoutLineBuf = '';
          checkReady();
        }
      });

      child.stderr.on('data', (chunk) => {
        stderrAll += chunk.toString('utf8');
      });

      child.once('error', onError);
      child.once('exit', onExit);

      if (signal) {
        if (signal.aborted) {
          onAbort();
          return;
        }
        signal.addEventListener('abort', onAbort, { once: true });
      }
    });
  } catch (err) {
    if (!exited) {
      try { child.kill('SIGKILL'); } catch { /* ignore */ }
      await exitPromise;
    }
    if (ownsDataDir) {
      try { fs.rmSync(effectiveDataDir, { recursive: true, force: true }); } catch { /* ignore */ }
    }
    throw err;
  } finally {
    process.removeListener('exit', onParentExit);
  }

  return {
    ...info,
    pid: child.pid,
    dataDir: effectiveDataDir,
    ownsDataDir,
    process: child,
    getStdout: () => stdoutAll,
    getStderr: () => stderrAll,
    killSync,
    stop,
  };
}
