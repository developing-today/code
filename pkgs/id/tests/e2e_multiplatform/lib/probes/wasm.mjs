import { execFile } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';
import {
  E2EAssertionError,
  MissingArtifactError,
} from '../assertions.mjs';
import { buildToolchainEnv } from '../targets.mjs';

const execFileAsync = promisify(execFile);

export const WEB_REQUIRED_EXPORTS = Object.freeze([
  'memory',
  'web_abi_version',
  'web_alloc',
  'web_free',
  'web_init',
  'web_update',
  'web_view',
  'web_layout',
  'web_records',
  'web_wants',
  'web_snapshot',
  'web_restore',
  'web_out_len',
  'web_error_ptr',
  'web_error_len',
]);

export const WEB_CORE_EXPORTS = Object.freeze(
  WEB_REQUIRED_EXPORTS.filter((n) => n !== 'web_error_ptr' && n !== 'web_error_len'),
);

export const PLAZA_REQUIRED_EXPORTS = Object.freeze([
  'memory',
  'plaza_alloc',
  'plaza_free',
  'plaza_init',
  'plaza_update',
  'plaza_view',
  'plaza_out_len',
]);

export const PLAZA_OPTIONAL_EXPORTS = Object.freeze([
  'plaza_abi_version',
  'plaza_layout',
  'plaza_records',
  'plaza_wants',
  'plaza_snapshot',
  'plaza_restore',
  'plaza_error_ptr',
  'plaza_error_len',
]);

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder('utf-8', { fatal: true });
const lossyTextDecoder = new TextDecoder('utf-8', { fatal: false });

function loadWasmBytes(wasmPathOrBytes) {
  if (wasmPathOrBytes instanceof Uint8Array || Buffer.isBuffer(wasmPathOrBytes)) {
    return { bytes: new Uint8Array(wasmPathOrBytes.buffer, wasmPathOrBytes.byteOffset, wasmPathOrBytes.byteLength), filePath: null };
  }
  if (typeof wasmPathOrBytes === 'string') {
    if (!fs.existsSync(wasmPathOrBytes)) {
      throw new MissingArtifactError('WASM binary', wasmPathOrBytes);
    }
    const buf = fs.readFileSync(wasmPathOrBytes);
    return { bytes: new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength), filePath: wasmPathOrBytes };
  }
  throw new E2EAssertionError(`Expected WASM file path or Uint8Array, got ${typeof wasmPathOrBytes}`);
}

async function withTempWasmFile(wasmPathOrBytes, fn) {
  const { bytes, filePath } = loadWasmBytes(wasmPathOrBytes);
  if (filePath) {
    return fn(filePath, bytes);
  }
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'e2e-wasm-'));
  const tmpFile = path.join(tmpDir, 'module.wasm');
  try {
    fs.writeFileSync(tmpFile, bytes);
    return await fn(tmpFile, bytes);
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

/**
 * Validate a WASM binary via `wasm-tools validate` and `WebAssembly.compile`.
 */
export async function validateWasm(wasmPathOrBytes, {
  prefix = 'web',
  requireDiagnostics = true,
  runWasmTools = true,
  timeoutMs = 15000,
} = {}) {
  const errors = [];
  const { bytes } = loadWasmBytes(wasmPathOrBytes);
  let wasmToolsValidated = false;

  if (runWasmTools) {
    await withTempWasmFile(wasmPathOrBytes, async (filePath) => {
      try {
        await execFileAsync('wasm-tools', ['validate', filePath], {
          env: buildToolchainEnv(),
          timeout: timeoutMs,
        });
        wasmToolsValidated = true;
      } catch (err) {
        errors.push(`wasm-tools validate failed: ${(err.stderr || err.message || String(err)).trim()}`);
      }
    });
  }

  let mod = null;
  try {
    mod = await WebAssembly.compile(bytes);
  } catch (err) {
    errors.push(`WebAssembly.compile failed: ${err.message}`);
  }

  const imports = mod ? WebAssembly.Module.imports(mod) : [];
  if (imports.length > 0) {
    errors.push(
      `Module has ${imports.length} forbidden import(s): ${imports.map((i) => `${i.module}.${i.name}`).join(', ')}`,
    );
  }

  const exportInspection = mod
    ? inspectCompiledExports(mod, { prefix, requireDiagnostics })
    : { ok: false, exports: [], missing: [], wrongKind: [], hasAllWebAbiV1: false, errors: [] };
  if (!exportInspection.ok) {
    for (const err of exportInspection.errors) {
      errors.push(err);
    }
  }

  return {
    ok: errors.length === 0,
    valid: errors.length === 0,
    wasmToolsValidated,
    byteLength: bytes.byteLength,
    imports,
    exports: exportInspection.exports,
    missingExports: exportInspection.missing,
    wrongKindExports: exportInspection.wrongKind,
    errors,
  };
}

export const validateWasmBinary = validateWasm;

function stripWatStringsAndComments(wat) {
  let out = '';
  let inString = false;
  let escaped = false;
  let blockDepth = 0;
  let inLineComment = false;

  for (let i = 0; i < wat.length; i++) {
    const ch = wat[i];
    const next = wat[i + 1];

    if (inLineComment) {
      if (ch === '\n') {
        inLineComment = false;
        out += '\n';
      }
      continue;
    }

    if (blockDepth > 0) {
      if (ch === '(' && next === ';') {
        blockDepth += 1;
        i += 1;
      } else if (ch === ';' && next === ')') {
        blockDepth -= 1;
        i += 1;
        out += ' ';
      } else if (ch === '\n') {
        out += '\n';
      }
      continue;
    }

    if (inString) {
      if (escaped) {
        escaped = false;
      } else if (ch === '\\') {
        escaped = true;
      } else if (ch === '"') {
        inString = false;
        out += '"';
      }
      continue;
    }

    if (ch === ';' && next === ';') {
      inLineComment = true;
      i += 1;
      continue;
    }
    if (ch === '(' && next === ';') {
      blockDepth += 1;
      i += 1;
      continue;
    }
    if (ch === '"') {
      inString = true;
      out += '"';
      continue;
    }

    out += ch;
  }
  return out;
}

/**
 * Double-verify zero imports via BOTH `wasm-tools print` AND `WebAssembly.instantiate(bytes, {})`.
 */
export async function checkZeroImports(wasmPathOrBytes, { runWasmTools = true, timeoutMs = 15000 } = {}) {
  const { bytes } = loadWasmBytes(wasmPathOrBytes);
  let watHasImport = false;
  let watImportLines = [];
  let wasmToolsError = null;

  if (runWasmTools) {
    await withTempWasmFile(wasmPathOrBytes, async (filePath) => {
      try {
        const { stdout } = await execFileAsync('wasm-tools', ['print', filePath], {
          env: buildToolchainEnv(),
          timeout: timeoutMs,
          maxBuffer: 64 * 1024 * 1024,
        });
        const rawLines = stdout.split('\n');
        const strippedLines = stripWatStringsAndComments(stdout).split('\n');
        for (let idx = 0; idx < strippedLines.length; idx++) {
          const sLine = strippedLines[idx];
          if (/^\s*\(\s*data\b/.test(sLine)) continue;
          if (/\(\s*import(?:\s|$|\))/.test(sLine)) {
            watImportLines.push(rawLines[idx] ?? sLine);
            if (watImportLines.length >= 16) break;
          }
        }
        watHasImport = watImportLines.length > 0;
      } catch (err) {
        wasmToolsError = (err.stderr || err.message || String(err)).trim();
      }
    });
  }

  let mod = null;
  let compileError = null;
  try {
    mod = await WebAssembly.compile(bytes);
  } catch (err) {
    compileError = err.message;
  }

  const imports = mod ? WebAssembly.Module.imports(mod) : [];
  let instantiated = false;
  let instantiateError = null;

  if (mod) {
    try {
      await WebAssembly.instantiate(mod, {});
      instantiated = true;
    } catch (err) {
      instantiateError = err.message;
    }
  }

  const ok = !wasmToolsError && !compileError && !watHasImport && imports.length === 0 && instantiated;
  return {
    ok,
    importCount: imports.length,
    imports,
    watHasImport,
    watImportLines,
    instantiated,
    error: ok
      ? null
      : (compileError
        || wasmToolsError
        || (imports.length > 0 ? `Found ${imports.length} WASM import(s): ${imports.map((i) => `${i.module}.${i.name}`).join(', ')}` : null)
        || (watHasImport ? `wasm-tools print detected (import ...): ${watImportLines[0]}` : null)
        || instantiateError),
  };
}

function inspectCompiledExports(mod, { prefix = 'web', requireDiagnostics = true } = {}) {
  const exports = WebAssembly.Module.exports(mod);
  const byName = new Map(exports.map((e) => [e.name, e.kind]));
  const required = prefix === 'plaza'
    ? PLAZA_REQUIRED_EXPORTS
    : (requireDiagnostics ? WEB_REQUIRED_EXPORTS : WEB_CORE_EXPORTS);

  const missing = [];
  const wrongKind = [];
  const errors = [];

  for (const name of required) {
    const expectedKind = name === 'memory' ? 'memory' : 'function';
    if (!byName.has(name)) {
      missing.push(name);
      errors.push(`Missing required export "${name}" (${expectedKind})`);
    } else if (byName.get(name) !== expectedKind) {
      wrongKind.push({ name, expected: expectedKind, actual: byName.get(name) });
      errors.push(`Export "${name}" has kind "${byName.get(name)}", expected "${expectedKind}"`);
    }
  }

  // Plaza snapshot/restore all-or-nothing pairing + optional export kind checks.
  if (prefix === 'plaza') {
    for (const optName of PLAZA_OPTIONAL_EXPORTS) {
      if (byName.has(optName) && byName.get(optName) !== 'function') {
        wrongKind.push({ name: optName, expected: 'function', actual: byName.get(optName) });
        errors.push(`Optional Plaza export "${optName}" has kind "${byName.get(optName)}", expected "function"`);
      }
    }
    const hasSnap = byName.has('plaza_snapshot');
    const hasRestore = byName.has('plaza_restore');
    if (hasSnap !== hasRestore) {
      errors.push('Plaza ABI requires plaza_snapshot and plaza_restore to be exported as an all-or-nothing pair');
    }
  }

  const hasAllWebAbiV1 = WEB_REQUIRED_EXPORTS.every((name) => {
    const expectedKind = name === 'memory' ? 'memory' : 'function';
    return byName.get(name) === expectedKind;
  });

  return {
    ok: errors.length === 0,
    exports,
    missing,
    wrongKind,
    hasAllWebAbiV1,
    errors,
  };
}

/**
 * Inspect exports of a WASM module for ABI v1 compliance.
 */
export async function inspectExports(wasmPathOrBytes, { prefix = 'web', requireDiagnostics = true } = {}) {
  const { bytes } = loadWasmBytes(wasmPathOrBytes);
  let mod;
  try {
    mod = await WebAssembly.compile(bytes);
  } catch (err) {
    return {
      ok: false,
      exports: [],
      missing: [],
      wrongKind: [],
      hasAllWebAbiV1: false,
      errors: [`WebAssembly.compile failed: ${err.message}`],
    };
  }
  return inspectCompiledExports(mod, { prefix, requireDiagnostics });
}

/**
 * Parse a view string into Screen JSON v1, Semantic JSON v1, or plain text.
 */
export function parseView(raw) {
  if (typeof raw !== 'string') {
    return { kind: 'text', raw: String(raw ?? '') };
  }
  const trimmed = raw.trim();
  if (trimmed.startsWith('{')) {
    try {
      const parsed = JSON.parse(trimmed);
      if (parsed && typeof parsed === 'object') {
        if (parsed.kind === 'screen') {
          return { kind: 'screen', doc: parsed, raw };
        }
        if (parsed.kind === 'semantic') {
          return { kind: 'semantic', doc: parsed, raw };
        }
      }
    } catch {
      // Fall through to plain text.
    }
  }
  return { kind: 'text', text: raw, raw };
}

/**
 * Validate a Screen JSON v1 payload emitted by Screen.roc.
 * Explicitly verifies style spans use `"length"` (catching `"len"`-only drift).
 */
export function validateScreenJsonV1(doc, { strictLengthKey = true } = {}) {
  const errors = [];
  if (!doc || typeof doc !== 'object') {
    return { ok: false, errors: ['Screen document is not an object'] };
  }
  if (doc.kind !== 'screen') errors.push(`Expected kind="screen", got ${JSON.stringify(doc.kind)}`);
  if (doc.version !== 1) errors.push(`Expected version=1, got ${JSON.stringify(doc.version)}`);
  if (!Number.isInteger(doc.width) || doc.width <= 0) errors.push(`Invalid width: ${doc.width}`);
  if (!Number.isInteger(doc.height) || doc.height <= 0) errors.push(`Invalid height: ${doc.height}`);
  if (!Array.isArray(doc.rows) || doc.rows.length !== doc.height) {
    errors.push(`rows.length (${doc.rows?.length}) must equal height (${doc.height})`);
  } else {
    for (let y = 0; y < doc.rows.length; y++) {
      if (typeof doc.rows[y] !== 'string') {
        errors.push(`rows[${y}] must be a string, got ${typeof doc.rows[y]}`);
      }
    }
  }
  if (!Array.isArray(doc.styles) || doc.styles.length !== doc.height) {
    errors.push(`styles.length (${doc.styles?.length}) must equal height (${doc.height})`);
  }

  let totalSpans = 0;
  let lengthSpans = 0;
  let legacyLenOnlySpans = 0;

  if (Array.isArray(doc.styles)) {
    for (let y = 0; y < doc.styles.length; y++) {
      const rowSpans = doc.styles[y];
      if (!Array.isArray(rowSpans)) {
        errors.push(`styles[${y}] is not an array`);
        continue;
      }
      for (let i = 0; i < rowSpans.length; i++) {
        const s = rowSpans[i];
        totalSpans += 1;
        if (!s || typeof s !== 'object') {
          errors.push(`styles[${y}][${i}] is not an object`);
          continue;
        }
        if (!Number.isInteger(s.x) || s.x < 0) errors.push(`styles[${y}][${i}].x invalid: ${s.x}`);
        const hasLength = Number.isInteger(s.length) && s.length > 0;
        const hasLen = Number.isInteger(s.len) && s.len > 0;
        if (hasLength) {
          lengthSpans += 1;
        } else if (hasLen) {
          legacyLenOnlySpans += 1;
          if (strictLengthKey) {
            errors.push(`styles[${y}][${i}] uses legacy "len" without canonical Screen JSON v1 "length"`);
          }
        } else {
          errors.push(`styles[${y}][${i}] missing positive integer "length"`);
        }
        if (!Number.isInteger(s.fg) || s.fg < 0 || s.fg > 255) {
          errors.push(`styles[${y}][${i}].fg out of 0..255: ${s.fg}`);
        }
        if (!Number.isInteger(s.bg) || s.bg < 0 || s.bg > 255) {
          errors.push(`styles[${y}][${i}].bg out of 0..255: ${s.bg}`);
        }
        if (typeof s.bold !== 'boolean') {
          errors.push(`styles[${y}][${i}].bold must be boolean, got ${typeof s.bold}`);
        }
      }
    }
  }

  return {
    ok: errors.length === 0,
    errors,
    totalSpans,
    lengthSpans,
    legacyLenOnlySpans,
  };
}

/**
 * Validate a Semantic UI JSON v1 payload emitted by Ui.roc / WorldSurface::Semantic.
 */
export function validateSemanticJsonV1(doc) {
  const errors = [];
  if (!doc || typeof doc !== 'object') {
    return { ok: false, errors: ['Semantic document is not an object'] };
  }
  if (doc.kind !== 'semantic') errors.push(`Expected kind="semantic", got ${JSON.stringify(doc.kind)}`);
  if (doc.version !== 1) errors.push(`Expected version=1, got ${JSON.stringify(doc.version)}`);
  if (typeof doc.title !== 'string') errors.push('Missing string "title"');
  if (!doc.root || typeof doc.root !== 'object') errors.push('Missing object "root"');
  if (doc.actions !== undefined && !Array.isArray(doc.actions)) {
    errors.push('"actions" must be an array when present');
  }
  return { ok: errors.length === 0, errors };
}

/**
 * Clean, zero-dependency ABI v1 session runner for both `web_*` and `plaza_*` WASM modules.
 */
export class WasmAppSession {
  constructor(instance, bytes, prefix, seed) {
    this.instance = instance;
    this.exports = instance.exports;
    this.bytes = bytes;
    this.prefix = prefix;
    this.seed = BigInt(seed);
    this.model = 0;
    this._abiVersion = null;
  }

  fn(suffix) {
    return this.exports[`${this.prefix}_${suffix}`];
  }

  static async open(wasmPathOrBytes, { prefix = 'web', seed = 0n, requireAbiVersion = (prefix === 'web') } = {}) {
    const { bytes } = loadWasmBytes(wasmPathOrBytes);
    const mod = await WebAssembly.compile(bytes);
    const imports = WebAssembly.Module.imports(mod);
    if (imports.length > 0) {
      throw new E2EAssertionError(
        `Refusing to instantiate WASM with ${imports.length} import(s): ${imports.map((i) => `${i.module}.${i.name}`).join(', ')}`,
        { code: 'WASM_IMPORTS_FORBIDDEN', details: { imports } },
      );
    }
    let instance;
    try {
      instance = await WebAssembly.instantiate(mod, {});
    } catch (err) {
      throw new E2EAssertionError(`WASM instantiation failed: ${err.message}`, {
        code: 'WASM_TRAP',
        details: { rawError: err.message },
      });
    }
    const session = new WasmAppSession(instance, bytes, prefix, seed);

    const abiFn = session.fn('abi_version');
    if (typeof abiFn === 'function') {
      const version = session.#callGuarded('abi_version', () => session.#requireI32Return('abi_version', abiFn()));
      session._abiVersion = version;
      if (version !== 1) {
        throw new E2EAssertionError(
          `Expected ${prefix}_abi_version() === 1, got ${version}`,
          { code: 'WASM_ABI_VERSION_MISMATCH', expected: 1, actual: version },
        );
      }
    } else if (requireAbiVersion) {
      throw new E2EAssertionError(`Missing required export ${prefix}_abi_version`, {
        code: 'WASM_MISSING_EXPORT',
      });
    }

    const initFn = session.fn('init');
    if (typeof initFn !== 'function') {
      throw new E2EAssertionError(`Missing required export ${prefix}_init`, {
        code: 'WASM_MISSING_EXPORT',
      });
    }
    session.model = session.#callGuarded('init', () => session.#requireI32Return('init', initFn(session.seed)));
    return session;
  }

  #requireI32Return(opName, val) {
    if (typeof val !== 'number' || !Number.isSafeInteger(val) || val < -2147483648 || val > 4294967295) {
      const desc = typeof val === 'bigint' ? `bigint (${val}n)` : `${typeof val} (${String(val)})`;
      throw new E2EAssertionError(
        `WASM ${this.prefix}_${opName} returned invalid i32 value: expected integer number, got ${desc}`,
        { code: 'WASM_ABI_TYPE_ERROR', details: { opName, actualType: typeof val } },
      );
    }
    return val;
  }

  abiVersion() {
    const abiFn = this.fn('abi_version');
    return typeof abiFn === 'function'
      ? this.#callGuarded('abi_version', () => this.#requireI32Return('abi_version', abiFn()))
      : null;
  }

  lastError() {
    const errPtrFn = this.fn('error_ptr');
    const errLenFn = this.fn('error_len');
    if (typeof errPtrFn !== 'function' || typeof errLenFn !== 'function') {
      return null;
    }
    const len = this.#callGuarded(
      'error_len',
      () => this.#requireI32Return('error_len', errLenFn()),
      { readGuestError: false },
    ) >>> 0;
    if (len === 0) return null;
    const ptr = this.#callGuarded(
      'error_ptr',
      () => this.#requireI32Return('error_ptr', errPtrFn()),
      { readGuestError: false },
    ) >>> 0;
    if (!this.exports.memory) return null;
    const mem = new Uint8Array(this.exports.memory.buffer);
    if (ptr + len > mem.byteLength) return null;
    return lossyTextDecoder.decode(mem.subarray(ptr, ptr + len));
  }

  #readOutput(ptr, opName = 'output') {
    const uptr = this.#requireI32Return(opName, ptr) >>> 0;
    const outLenFn = this.fn('out_len');
    if (typeof outLenFn !== 'function') {
      throw new E2EAssertionError(`Missing export ${this.prefix}_out_len`, { code: 'WASM_MISSING_EXPORT' });
    }
    const len = this.#callGuarded('out_len', () => this.#requireI32Return('out_len', outLenFn())) >>> 0;
    if (len === 0) return '';
    if (!this.exports.memory) {
      throw new E2EAssertionError('Missing required export memory', { code: 'WASM_MISSING_EXPORT' });
    }
    const mem = new Uint8Array(this.exports.memory.buffer);
    if (uptr + len > mem.byteLength) {
      throw new E2EAssertionError(
        `WASM output slice [${uptr}..${uptr + len}] exceeds linear memory (${mem.byteLength} bytes)`,
        { code: 'WASM_MEMORY_OOB' },
      );
    }
    try {
      return textDecoder.decode(mem.subarray(uptr, uptr + len));
    } catch (err) {
      throw new E2EAssertionError(
        `WASM output slice [${uptr}..${uptr + len}] contains invalid UTF-8: ${err.message}`,
        { code: 'WASM_INVALID_UTF8', details: { ptr: uptr, len } },
      );
    }
  }

  #withGuestBytes(text, callback) {
    const encoded = textEncoder.encode(String(text));
    const allocLen = Math.max(encoded.length, 1);
    const allocFn = this.fn('alloc');
    const freeFn = this.fn('free');
    if (typeof allocFn !== 'function') {
      throw new E2EAssertionError(`Missing export ${this.prefix}_alloc`, { code: 'WASM_MISSING_EXPORT' });
    }
    if (typeof freeFn !== 'function') {
      throw new E2EAssertionError(`Missing export ${this.prefix}_free`, { code: 'WASM_MISSING_EXPORT' });
    }
    if (!this.exports.memory) {
      throw new E2EAssertionError('Missing required export memory', { code: 'WASM_MISSING_EXPORT' });
    }
    const ptr = this.#requireI32Return('alloc', allocFn(allocLen));
    const uptr = ptr >>> 0;
    try {
      const mem = new Uint8Array(this.exports.memory.buffer);
      if (uptr + encoded.length > mem.byteLength) {
        throw new E2EAssertionError(
          `WASM alloc slice [${uptr}..${uptr + encoded.length}] exceeds linear memory (${mem.byteLength} bytes)`,
          { code: 'WASM_MEMORY_OOB' },
        );
      }
      mem.set(encoded, uptr);
      return callback(ptr, encoded.length);
    } finally {
      freeFn(ptr, allocLen);
    }
  }

  #callGuarded(opName, fn, { readGuestError = true } = {}) {
    try {
      return fn();
    } catch (err) {
      if (err instanceof E2EAssertionError) {
        throw err;
      }
      let guestMsg = null;
      if (readGuestError && opName !== 'error_len' && opName !== 'error_ptr') {
        try {
          guestMsg = this.lastError();
        } catch {
          guestMsg = null;
        }
      }
      const wrapped = new E2EAssertionError(
        `WASM ${this.prefix}_${opName} trapped: ${err.message}${guestMsg ? ` (guest error: ${guestMsg})` : ''}`,
        {
          code: 'WASM_TRAP',
          details: { opName, rawError: err.message, guestError: guestMsg },
        },
      );
      wrapped.guestError = guestMsg;
      wrapped.cause = err;
      throw wrapped;
    }
  }

  update(participant, text) {
    const updateFn = this.fn('update');
    this.model = this.#callGuarded('update', () =>
      this.#requireI32Return('update', this.#withGuestBytes(text, (ptr, len) => updateFn(this.model, participant | 0, ptr, len))),
    );
    return this.model;
  }

  sendHostEvent(eventObj) {
    return this.update(0, typeof eventObj === 'string' ? eventObj : JSON.stringify(eventObj));
  }

  view() {
    const viewFn = this.fn('view');
    const ptr = this.#callGuarded('view', () => this.#requireI32Return('view', viewFn(this.model)));
    return this.#readOutput(ptr, 'view');
  }

  layout(width, height) {
    const layoutFn = this.fn('layout');
    if (typeof layoutFn !== 'function') {
      throw new E2EAssertionError(`Missing export ${this.prefix}_layout`, { code: 'WASM_MISSING_EXPORT' });
    }
    const ptr = this.#callGuarded('layout', () => this.#requireI32Return('layout', layoutFn(this.model, BigInt(width), BigInt(height))));
    return this.#readOutput(ptr, 'layout');
  }

  recordsRaw() {
    const recordsFn = this.fn('records');
    if (typeof recordsFn !== 'function') {
      throw new E2EAssertionError(`Missing export ${this.prefix}_records`, { code: 'WASM_MISSING_EXPORT' });
    }
    const ptr = this.#callGuarded('records', () => this.#requireI32Return('records', recordsFn(this.model)));
    return this.#readOutput(ptr, 'records');
  }

  records() {
    const raw = this.recordsRaw();
    return raw.trim() ? JSON.parse(raw) : {};
  }

  wantsRaw() {
    const wantsFn = this.fn('wants');
    if (typeof wantsFn !== 'function') {
      throw new E2EAssertionError(`Missing export ${this.prefix}_wants`, { code: 'WASM_MISSING_EXPORT' });
    }
    const ptr = this.#callGuarded('wants', () => this.#requireI32Return('wants', wantsFn(this.model)));
    return this.#readOutput(ptr, 'wants');
  }

  wants() {
    const raw = this.wantsRaw();
    return raw.trim() ? JSON.parse(raw) : {};
  }

  snapshot() {
    const snapFn = this.fn('snapshot');
    if (typeof snapFn !== 'function') {
      throw new E2EAssertionError(`Missing export ${this.prefix}_snapshot`, { code: 'WASM_MISSING_EXPORT' });
    }
    const ptr = this.#callGuarded('snapshot', () => this.#requireI32Return('snapshot', snapFn(this.model)));
    return this.#readOutput(ptr, 'snapshot');
  }

  restore(snapshotText) {
    const restoreFn = this.fn('restore');
    if (typeof restoreFn !== 'function') {
      throw new E2EAssertionError(`Missing export ${this.prefix}_restore`, { code: 'WASM_MISSING_EXPORT' });
    }
    this.model = this.#callGuarded('restore', () =>
      this.#requireI32Return('restore', this.#withGuestBytes(snapshotText, (ptr, len) => restoreFn(ptr, len))),
    );
    return this.model;
  }

  async verifySnapshotRoundTrip() {
    const hasRecords = typeof this.fn('records') === 'function';
    let snap1 = null;
    let rec1 = null;
    let view1 = null;
    let snap2 = null;
    let rec2 = null;
    let view2 = null;

    try {
      snap1 = this.snapshot();
      rec1 = hasRecords ? this.recordsRaw() : null;
      view1 = this.view();
    } catch (err) {
      return {
        ok: false,
        errors: [`snapshot round-trip capture failed: ${err.message}`],
        errorCode: err.code ?? 'WASM_RUNTIME_ERROR',
        snap1,
        snap2,
        rec1,
        rec2,
        view1,
        view2,
      };
    }

    let fresh;
    try {
      fresh = await WasmAppSession.open(this.bytes, { prefix: this.prefix, seed: this.seed });
    } catch (err) {
      return {
        ok: false,
        errors: [`failed to open fresh session for snapshot round-trip: ${err.message}`],
        errorCode: err.code ?? 'WASM_RUNTIME_ERROR',
        snap1,
        snap2,
        rec1,
        rec2,
        view1,
        view2,
      };
    }

    try {
      fresh.restore(snap1);
    } catch (err) {
      return {
        ok: false,
        errors: [`restore() trapped during snapshot round-trip: ${err.message}`],
        errorCode: err.code ?? 'WASM_TRAP',
        snap1,
        snap2: null,
        rec1,
        rec2: null,
        view1,
        view2: null,
      };
    }

    try {
      snap2 = fresh.snapshot();
      rec2 = hasRecords && typeof fresh.fn('records') === 'function' ? fresh.recordsRaw() : null;
      view2 = fresh.view();
    } catch (err) {
      return {
        ok: false,
        errors: [`post-restore inspection failed during snapshot round-trip: ${err.message}`],
        errorCode: err.code ?? 'WASM_RUNTIME_ERROR',
        snap1,
        snap2,
        rec1,
        rec2,
        view1,
        view2,
      };
    }

    const errors = [];
    if (hasRecords && rec2 !== rec1) errors.push(`records mismatch after restore: ${rec2} !== ${rec1}`);
    if (snap2 !== snap1) errors.push(`snapshot mismatch after restore: ${snap2} !== ${snap1}`);
    if (view2 !== view1) errors.push(`view mismatch after restore`);
    return { ok: errors.length === 0, errors, snap1, snap2, rec1, rec2, view1, view2 };
  }

  verifyMalformedRestoreTotal(garbage = '<<<malformed-not-json-\x00-snapshot>>>') {
    try {
      this.restore(garbage);
      const afterView = this.view();
      return { ok: typeof afterView === 'string', afterView, error: null };
    } catch (err) {
      return { ok: false, afterView: null, error: err.message, guestError: err.guestError ?? null };
    }
  }
}

/**
 * High-level opaque-box lifecycle verifier for `roc-web-wasm` ABI v1 modules.
 * Exercises: validateWasm, checkZeroImports, inspectExports, web_init, web_view,
 * web_layout, web_records, web_wants, web_update(events), web_snapshot, web_restore,
 * malformed restore totality, Screen/Semantic JSON validation, and optional real
 * headless-Chrome renderer.mjs span verification.
 */
export async function runWebWasmLifecycle(wasmPathOrBytes, events = [], {
  prefix = 'web',
  seed = 0n,
  layoutWidth = 80,
  layoutHeight = 24,
  runWasmTools = true,
  verifyRestore = true,
  verifyMalformedRestore = true,
  strictScreenLengthKey = true,
} = {}) {
  const validation = await validateWasm(wasmPathOrBytes, { prefix, runWasmTools });
  const zeroImports = await checkZeroImports(wasmPathOrBytes, { runWasmTools });
  const exportCheck = await inspectExports(wasmPathOrBytes, { prefix });

  if (!validation.ok || !zeroImports.ok || !exportCheck.ok) {
    return {
      ok: false,
      validation,
      zeroImports,
      exportCheck,
      errors: [
        ...validation.errors,
        ...(zeroImports.error ? [zeroImports.error] : []),
        ...exportCheck.errors,
      ],
    };
  }

  let session;
  let initialViewRaw;
  let initialLayoutRaw;
  let initialRecordsRaw;
  let initialWantsRaw;
  const eventTrace = [];
  let finalViewRaw;
  let finalLayoutRaw;
  let finalRecordsRaw;
  let finalWantsRaw;

  try {
    session = await WasmAppSession.open(wasmPathOrBytes, { prefix, seed });
    initialViewRaw = session.view();
    initialLayoutRaw = typeof session.fn('layout') === 'function'
      ? session.layout(layoutWidth, layoutHeight)
      : null;
    initialRecordsRaw = typeof session.fn('records') === 'function'
      ? session.recordsRaw()
      : null;
    initialWantsRaw = typeof session.fn('wants') === 'function'
      ? session.wantsRaw()
      : null;

    for (const ev of events) {
      if (ev && typeof ev === 'object' && 'hostEvent' in ev) {
        session.sendHostEvent(ev.hostEvent);
      } else if (ev && typeof ev === 'object') {
        session.update(ev.participant ?? 1, ev.input ?? '');
      } else {
        session.update(1, String(ev));
      }
      eventTrace.push({
        event: ev,
        view: session.view(),
        recordsRaw: typeof session.fn('records') === 'function' ? session.recordsRaw() : null,
      });
    }

    finalViewRaw = session.view();
    finalLayoutRaw = typeof session.fn('layout') === 'function'
      ? session.layout(layoutWidth, layoutHeight)
      : null;
    finalRecordsRaw = typeof session.fn('records') === 'function'
      ? session.recordsRaw()
      : null;
    finalWantsRaw = typeof session.fn('wants') === 'function'
      ? session.wantsRaw()
      : null;
  } catch (err) {
    if (err instanceof E2EAssertionError || err instanceof WebAssembly.RuntimeError) {
      return {
        ok: false,
        abiVersion: session?._abiVersion ?? null,
        validation,
        zeroImports,
        exportCheck,
        errorCode: err.code ?? 'WASM_RUNTIME_ERROR',
        errors: [err.message],
      };
    }
    throw err;
  }

  const finalParsedView = parseView(finalViewRaw);
  const finalParsedLayout = finalLayoutRaw !== null ? parseView(finalLayoutRaw) : null;

  const errors = [];
  let screenValidation = null;
  let semanticValidation = null;
  let layoutScreenValidation = null;
  let layoutSemanticValidation = null;

  if (finalParsedView.kind === 'screen') {
    screenValidation = validateScreenJsonV1(finalParsedView.doc, { strictLengthKey: strictScreenLengthKey });
    if (!screenValidation.ok) errors.push(...screenValidation.errors);
  } else if (finalParsedView.kind === 'semantic') {
    semanticValidation = validateSemanticJsonV1(finalParsedView.doc);
    if (!semanticValidation.ok) errors.push(...semanticValidation.errors);
  }

  if (finalParsedLayout?.kind === 'screen') {
    layoutScreenValidation = validateScreenJsonV1(finalParsedLayout.doc, { strictLengthKey: strictScreenLengthKey });
    if (!layoutScreenValidation.ok) {
      errors.push(...layoutScreenValidation.errors.map((e) => `layout(): ${e}`));
    }
  } else if (finalParsedLayout?.kind === 'semantic') {
    layoutSemanticValidation = validateSemanticJsonV1(finalParsedLayout.doc);
    if (!layoutSemanticValidation.ok) {
      errors.push(...layoutSemanticValidation.errors.map((e) => `layout(): ${e}`));
    }
  }

  let parsedRecords = null;
  if (finalRecordsRaw !== null && finalRecordsRaw.trim() !== '') {
    try {
      parsedRecords = JSON.parse(finalRecordsRaw);
    } catch (err) {
      errors.push(`records() returned invalid JSON: ${err.message}`);
    }
  }

  let parsedWants = null;
  if (finalWantsRaw !== null && finalWantsRaw.trim() !== '') {
    try {
      parsedWants = JSON.parse(finalWantsRaw);
    } catch (err) {
      errors.push(`wants() returned invalid JSON: ${err.message}`);
    }
  }

  let snapshotRoundTrip = null;
  if (verifyRestore && typeof session.fn('snapshot') === 'function' && typeof session.fn('restore') === 'function') {
    try {
      snapshotRoundTrip = await session.verifySnapshotRoundTrip();
      if (!snapshotRoundTrip.ok) errors.push(...snapshotRoundTrip.errors);
    } catch (err) {
      snapshotRoundTrip = { ok: false, errors: [err.message] };
      errors.push(`verifySnapshotRoundTrip failed: ${err.message}`);
    }
  }

  let malformedRestore = null;
  if (verifyMalformedRestore && typeof session.fn('restore') === 'function') {
    try {
      const freshForGarbage = await WasmAppSession.open(wasmPathOrBytes, { prefix, seed });
      malformedRestore = freshForGarbage.verifyMalformedRestoreTotal();
      if (!malformedRestore.ok) {
        errors.push(`Malformed restore trapped instead of being total: ${malformedRestore.error}`);
      }
    } catch (err) {
      malformedRestore = { ok: false, afterView: null, error: err.message };
      errors.push(`Malformed restore check failed: ${err.message}`);
    }
  }

  let abiVersion = session._abiVersion ?? null;
  try {
    abiVersion = session.abiVersion();
  } catch (err) {
    errors.push(`abi_version() failed: ${err.message}`);
  }

  let lastError = null;
  try {
    lastError = session.lastError();
  } catch (err) {
    errors.push(`lastError() failed: ${err.message}`);
  }

  return {
    ok: errors.length === 0,
    abiVersion,
    validation,
    zeroImports,
    exportCheck,
    initial: {
      view: initialViewRaw,
      parsedView: parseView(initialViewRaw),
      layout: initialLayoutRaw,
      parsedLayout: initialLayoutRaw !== null ? parseView(initialLayoutRaw) : null,
      recordsRaw: initialRecordsRaw,
      wantsRaw: initialWantsRaw,
    },
    final: {
      view: finalViewRaw,
      parsedView: finalParsedView,
      layout: finalLayoutRaw,
      parsedLayout: finalParsedLayout,
      recordsRaw: finalRecordsRaw,
      records: parsedRecords,
      wantsRaw: finalWantsRaw,
      wants: parsedWants,
    },
    eventTrace,
    screenValidation,
    semanticValidation,
    layoutScreenValidation,
    layoutSemanticValidation,
    snapshotRoundTrip,
    malformedRestore,
    lastError,
    errors,
  };
}

// ---------------------------------------------------------------------------
// Pure-JS Valid WASM ABI v1 Binary Encoder (for Self-Test & Synthetic Fixtures)
// ---------------------------------------------------------------------------

function uleb128(value) {
  let v = value >>> 0;
  const out = [];
  do {
    let byte = v & 0x7f;
    v >>>= 7;
    if (v !== 0) byte |= 0x80;
    out.push(byte);
  } while (v !== 0);
  return out;
}

function sleb128(value) {
  let v = value | 0;
  const out = [];
  let more = true;
  while (more) {
    let byte = v & 0x7f;
    v >>= 7;
    if ((v === 0 && (byte & 0x40) === 0) || (v === -1 && (byte & 0x40) !== 0)) {
      more = false;
    } else {
      byte |= 0x80;
    }
    out.push(byte);
  }
  return out;
}

function encodeString(str) {
  const bytes = textEncoder.encode(str);
  return [...uleb128(bytes.length), ...bytes];
}

function encodeSection(id, payloadBytes) {
  return [id, ...uleb128(payloadBytes.length), ...payloadBytes];
}

function encodeVector(items) {
  const flat = [];
  for (const item of items) flat.push(...item);
  return [...uleb128(items.length), ...flat];
}

function encodeFuncBody(locals, instrBytes) {
  // locals: array of [count, valtype]
  const localVec = encodeVector(locals.map(([count, type]) => [...uleb128(count), type]));
  const body = [...localVec, ...instrBytes, 0x0b]; // end
  return [...uleb128(body.length), ...body];
}

function i32Const(n) {
  return [0x41, ...sleb128(n)];
}

function toUtf8Bytes(val, fallback) {
  if (val === undefined || val === null) {
    return fallback instanceof Uint8Array ? fallback : textEncoder.encode(fallback);
  }
  if (val instanceof Uint8Array || Buffer.isBuffer(val)) {
    return new Uint8Array(val.buffer, val.byteOffset, val.byteLength);
  }
  if (typeof val === 'string') return textEncoder.encode(val);
  return textEncoder.encode(JSON.stringify(val));
}

/**
 * Build a genuine, valid WebAssembly binary matching the `web_*` or `plaza_*` ABI v1.
 * Supports positive compliant payloads AND intentional mutations (`addImport`,
 * `abiVersion`, `omitExport`, `trapOnUpdate`, `trapOnRestore`, `screenJson`, etc.).
 */
export function buildSyntheticWasm({
  prefix = 'web',
  abiVersion = 1,
  addImport = false,
  importModule = 'env',
  importName = 'rogue_io',
  omitExport = null,
  omitExports = [],
  trapOnUpdate = false,
  trapMessage = 'roc_panic: synthetic trap in web_update',
  trapOnRestore = false,
  trapOnSnapshot = false,
  trapOnAbiVersion = false,
  trapOnOutLen = false,
  trapOnErrorLen = false,
  returnI64Exports = [],
  screenJson = null,
  viewStr = null,
  layoutJson = null,
  layoutStr = null,
  recordsJson = null,
  recordsStr = null,
  wantsJson = null,
  wantsStr = null,
  snapshotJson = null,
  snapshotStr = null,
} = {}) {
  const defaultScreen = {
    kind: 'screen',
    version: 1,
    width: 12,
    height: 1,
    rows: ['Hello World!'],
    styles: [[{ x: 0, length: 5, fg: 196, bg: 0, bold: true }]],
  };

  const viewBytes = toUtf8Bytes(viewStr ?? screenJson, JSON.stringify(defaultScreen));
  const layoutBytes = toUtf8Bytes(layoutStr ?? layoutJson, viewBytes);
  const recordsBytes = toUtf8Bytes(recordsStr ?? recordsJson, JSON.stringify({ status: 'ok', moves: 0 }));
  const wantsBytes = toUtf8Bytes(wantsStr ?? wantsJson, JSON.stringify({ v: 1, subscribe: [], requests: [] }));
  const snapBytes = toUtf8Bytes(snapshotStr ?? snapshotJson, JSON.stringify({ v: 1, state: 'initial' }));
  const errBytes = toUtf8Bytes(trapMessage, 'roc_panic: trap');

  const MAX_SLOT = 4096;
  for (const [name, buf] of [
    ['view', viewBytes],
    ['layout', layoutBytes],
    ['records', recordsBytes],
    ['wants', wantsBytes],
    ['snapshot', snapBytes],
    ['error', errBytes],
  ]) {
    if (buf.length > MAX_SLOT) {
      throw new E2EAssertionError(`Synthetic WASM ${name} payload (${buf.length}B) exceeds ${MAX_SLOT}B slot`);
    }
  }

  const OFF_VIEW = 0;
  const OFF_LAYOUT = 4096;
  const OFF_RECORDS = 8192;
  const OFF_WANTS = 12288;
  const OFF_SNAP = 16384;
  const OFF_ERR = 20480;
  const OFF_BUMP_START = 24576;

  // Type section:
  const I32 = 0x7f;
  const I64 = 0x7e;
  const funcType = (params, results) => [0x60, ...uleb128(params.length), ...params, ...uleb128(results.length), ...results];
  const types = [
    funcType([], [I32]),                   // 0: () -> i32
    funcType([I32], [I32]),                // 1: (i32) -> i32
    funcType([I32, I32], []),              // 2: (i32, i32) -> ()
    funcType([I64], [I32]),                // 3: (i64) -> i32
    funcType([I32, I32, I32, I32], [I32]), // 4: (i32, i32, i32, i32) -> i32
    funcType([I32, I64, I64], [I32]),      // 5: (i32, i64, i64) -> i32
    funcType([I32, I32], [I32]),           // 6: (i32, i32) -> i32
    funcType([], []),                      // 7: () -> ()
    funcType([], [I64]),                   // 8: () -> i64
    funcType([I32], [I64]),                // 9: (i32) -> i64
    funcType([I64], [I64]),                // 10: (i64) -> i64
    funcType([I32, I32, I32, I32], [I64]), // 11: (i32, i32, i32, i32) -> i64
    funcType([I32, I64, I64], [I64]),      // 12: (i32, i64, i64) -> i64
    funcType([I32, I32], [I64]),           // 13: (i32, i32) -> i64
  ];

  const i64Set = new Set(returnI64Exports ?? []);
  const wantsI64 = (suffix) => i64Set.has(suffix) || i64Set.has(`${prefix}_${suffix}`);
  const i64TypeMap = new Map([[0, 8], [1, 9], [3, 10], [4, 11], [5, 12], [6, 13]]);
  const pickType = (suffix, baseIdx) => (wantsI64(suffix) && i64TypeMap.has(baseIdx) ? i64TypeMap.get(baseIdx) : baseIdx);

  // Defined functions in exact order:
  // 0: abi_version   (T0)
  // 1: alloc         (T1)
  // 2: free          (T2)
  // 3: init          (T3)
  // 4: update        (T4)
  // 5: view          (T1)
  // 6: layout        (T5)
  // 7: records       (T1)
  // 8: wants         (T1)
  // 9: snapshot      (T1)
  // 10: restore      (T6)
  // 11: out_len      (T0)
  // 12: error_ptr    (T0)
  // 13: error_len    (T0)
  const funcDefs = [
    { suffix: 'abi_version', typeIdx: pickType('abi_version', 0) },
    { suffix: 'alloc', typeIdx: pickType('alloc', 1) },
    { suffix: 'free', typeIdx: 2 },
    { suffix: 'init', typeIdx: pickType('init', 3) },
    { suffix: 'update', typeIdx: pickType('update', 4) },
    { suffix: 'view', typeIdx: pickType('view', 1) },
    { suffix: 'layout', typeIdx: pickType('layout', 5) },
    { suffix: 'records', typeIdx: pickType('records', 1) },
    { suffix: 'wants', typeIdx: pickType('wants', 1) },
    { suffix: 'snapshot', typeIdx: pickType('snapshot', 1) },
    { suffix: 'restore', typeIdx: pickType('restore', 6) },
    { suffix: 'out_len', typeIdx: pickType('out_len', 0) },
    { suffix: 'error_ptr', typeIdx: pickType('error_ptr', 0) },
    { suffix: 'error_len', typeIdx: pickType('error_len', 0) },
  ];

  const omitted = new Set([...(omitExports ?? []), ...(omitExport ? [omitExport] : [])]);
  const funcOffset = addImport ? 1 : 0;

  // Globals (all mut i32):
  // g0 = out_len (0)
  // g1 = bump_ptr (OFF_BUMP_START)
  // g2 = err_len (0)
  // g3 = model_counter (1)
  const mutI32Global = (initVal) => [I32, 0x01, ...i32Const(initVal), 0x0b];
  const globals = [
    mutI32Global(0),
    mutI32Global(OFF_BUMP_START),
    mutI32Global(0),
    mutI32Global(1),
  ];

  // Exports:
  const exportEntries = [];
  if (!omitted.has('memory')) {
    exportEntries.push([...encodeString('memory'), 0x02, ...uleb128(0)]);
  }
  for (let i = 0; i < funcDefs.length; i++) {
    const fullName = `${prefix}_${funcDefs[i].suffix}`;
    if (!omitted.has(fullName) && !omitted.has(funcDefs[i].suffix)) {
      exportEntries.push([...encodeString(fullName), 0x00, ...uleb128(i + funcOffset)]);
    }
  }

  const i64ExtendU = [0xad]; // i64.extend_i32_u
  const maybeWrapI64 = (suffix, instrs) => (wantsI64(suffix) ? [...instrs, ...i64ExtendU] : instrs);

  // Helper to emit a getter returning static buffer ptr & setting g0 = len
  const staticReturnBody = (suffix, offset, length) => encodeFuncBody([], maybeWrapI64(suffix, [
    ...i32Const(length),
    0x24, 0x00, // global.set 0 (out_len)
    ...i32Const(offset),
  ]));

  // Function bodies matching funcDefs order:
  const bodies = [
    // 0: abi_version() -> abiVersion (or trap!)
    trapOnAbiVersion
      ? encodeFuncBody([], [0x00])
      : encodeFuncBody([], maybeWrapI64('abi_version', [...i32Const(abiVersion)])),

    // 1: alloc(len) -> old_bump_ptr; g1 += len (wraps safely within 4 pages = 262144B)
    encodeFuncBody([[1, I32]], maybeWrapI64('alloc', [
      // if (g1 + local0 > 256000) g1 = OFF_BUMP_START
      0x23, 0x01,       // global.get 1
      0x20, 0x00,       // local.get 0
      0x6a,             // i32.add
      ...i32Const(256000),
      0x4b,             // i32.gt_u
      0x04, 0x40,       // if void
      ...i32Const(OFF_BUMP_START),
      0x24, 0x01,       // global.set 1
      0x0b,             // end
      0x23, 0x01,       // global.get 1
      0x22, 0x01,       // local.tee 1
      0x20, 0x00,       // local.get 0
      0x6a,             // i32.add
      0x24, 0x01,       // global.set 1
      0x20, 0x01,       // local.get 1
    ])),

    // 2: free(ptr, len) -> ()
    encodeFuncBody([], []),

    // 3: init(seed: i64) -> model (1)
    encodeFuncBody([], maybeWrapI64('init', [
      ...i32Const(1),
      0x24, 0x03, // global.set 3
      0x23, 0x03, // global.get 3
    ])),

    // 4: update(model, participant, ptr, len) -> model + 1 (or trap!)
    trapOnUpdate
      ? encodeFuncBody([], [
        ...i32Const(errBytes.length),
        0x24, 0x02, // global.set 2 (err_len)
        0x00,       // unreachable (trap!)
      ])
      : encodeFuncBody([], maybeWrapI64('update', [
        0x20, 0x00, // local.get 0 (model)
        ...i32Const(1),
        0x6a,       // i32.add
        0x24, 0x03, // global.set 3
        0x23, 0x03, // global.get 3
      ])),

    // 5: view(model) -> OFF_VIEW
    staticReturnBody('view', OFF_VIEW, viewBytes.length),

    // 6: layout(model, width: i64, height: i64) -> OFF_LAYOUT
    staticReturnBody('layout', OFF_LAYOUT, layoutBytes.length),

    // 7: records(model) -> OFF_RECORDS
    staticReturnBody('records', OFF_RECORDS, recordsBytes.length),

    // 8: wants(model) -> OFF_WANTS
    staticReturnBody('wants', OFF_WANTS, wantsBytes.length),

    // 9: snapshot(model) -> OFF_SNAP (or trap!)
    trapOnSnapshot
      ? encodeFuncBody([], [
        ...i32Const(errBytes.length),
        0x24, 0x02,
        0x00,
      ])
      : staticReturnBody('snapshot', OFF_SNAP, snapBytes.length),

    // 10: restore(ptr, len) -> model (1) (or trap if trapOnRestore)
    trapOnRestore
      ? encodeFuncBody([], [
        ...i32Const(errBytes.length),
        0x24, 0x02,
        0x00,
      ])
      : encodeFuncBody([], maybeWrapI64('restore', [
        ...i32Const(1),
        0x24, 0x03,
        0x23, 0x03,
      ])),

    // 11: out_len() -> g0 (or trap!)
    trapOnOutLen
      ? encodeFuncBody([], [0x00])
      : encodeFuncBody([], maybeWrapI64('out_len', [0x23, 0x00])),

    // 12: error_ptr() -> OFF_ERR
    encodeFuncBody([], maybeWrapI64('error_ptr', [...i32Const(OFF_ERR)])),

    // 13: error_len() -> g2 (or trap!)
    trapOnErrorLen
      ? encodeFuncBody([], [0x00])
      : encodeFuncBody([], maybeWrapI64('error_len', [0x23, 0x02])),
  ];

  // Active data segments:
  const makeDataSeg = (offset, bytes) => [
    0x00, // active memory 0
    ...i32Const(offset),
    0x0b, // end
    ...uleb128(bytes.length),
    ...bytes,
  ];
  const dataSegs = [
    makeDataSeg(OFF_VIEW, viewBytes),
    makeDataSeg(OFF_LAYOUT, layoutBytes),
    makeDataSeg(OFF_RECORDS, recordsBytes),
    makeDataSeg(OFF_WANTS, wantsBytes),
    makeDataSeg(OFF_SNAP, snapBytes),
    makeDataSeg(OFF_ERR, errBytes),
  ];

  const out = [
    0x00, 0x61, 0x73, 0x6d, // \0asm
    0x01, 0x00, 0x00, 0x00, // version 1
    // 1. Type section
    ...encodeSection(1, encodeVector(types)),
  ];

  // 2. Import section (only when mutated with addImport: true)
  if (addImport) {
    const imp = [
      ...encodeString(importModule),
      ...encodeString(importName),
      0x00, // func import
      ...uleb128(7), // type 7: () -> ()
    ];
    out.push(...encodeSection(2, encodeVector([imp])));
  }

  // 3. Function section
  out.push(...encodeSection(3, encodeVector(funcDefs.map((f) => uleb128(f.typeIdx)))));

  // 5. Memory section: 4 pages min (256 KiB), 16 pages max
  out.push(...encodeSection(5, encodeVector([[0x01, ...uleb128(4), ...uleb128(16)]])));

  // 6. Global section
  out.push(...encodeSection(6, encodeVector(globals)));

  // 7. Export section
  out.push(...encodeSection(7, encodeVector(exportEntries)));

  // 10. Code section
  out.push(...encodeSection(10, encodeVector(bodies)));

  // 11. Data section
  out.push(...encodeSection(11, encodeVector(dataSegs)));

  return new Uint8Array(out);
}
