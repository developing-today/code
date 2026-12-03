import fs from 'node:fs';
import path from 'node:path';
import { types } from 'node:util';

/**
 * Copy a fixture directory into `mutDir` so targeted fault-injection mutations
 * never disturb the shared compliant fixture context.
 */
export function cloneFixtureDir(srcDir, mutDir, subdirName = 'repo') {
  const dest = path.join(mutDir, subdirName);
  fs.cpSync(srcDir, dest, { recursive: true });
  return dest;
}

/**
 * Read a JSON file, apply `mutator(obj)` in place (or return replacement), and write back.
 */
export function mutateJsonFile(filePath, mutator) {
  const parsed = JSON.parse(fs.readFileSync(filePath, 'utf8'));
  const updated = mutator(parsed) ?? parsed;
  fs.writeFileSync(filePath, JSON.stringify(updated, null, 2), 'utf8');
  return updated;
}

const DISCOVERED_REPO_TARGET_KEYS = new Set([
  'repoRoot',
  'idRoot',
  'appsDir',
  'cratesDir',
  'examplesDir',
  'packagesDir',
  'conformYaml',
  'manifestJson',
  'manifestMd',
  'rendererPath',
  'idBinary',
  'rocWorldPackage',
  'rocWebWasmDir',
  'rocStdioDir',
  'rocHtmlDir',
  'rocGopherDir',
  'rocGeminiDir',
  'rocTelnetDir',
  'rocSshDir',
]);

const DISCOVERED_REPO_MAP_KEYS = new Set(['apps', 'crates', 'wasmModules']);

const TYPED_ARRAY_PROTO = Object.getPrototypeOf(Uint8Array.prototype);
const TYPED_ARRAY_BUFFER = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, 'buffer').get;
const TYPED_ARRAY_BYTE_OFFSET = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, 'byteOffset').get;
const TYPED_ARRAY_BYTE_LENGTH = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, 'byteLength').get;

function setOwnDataProp(obj, key, value) {
  Object.defineProperty(obj, key, {
    value,
    enumerable: true,
    writable: true,
    configurable: true,
  });
}

function isPlainObject(val) {
  if (val === null || typeof val !== 'object' || Array.isArray(val) || types.isProxy(val)) {
    return false;
  }
  const proto = Object.getPrototypeOf(val);
  return proto === Object.prototype || proto === null;
}

function hasUnsafeOwnProps(obj) {
  if (Object.getOwnPropertySymbols(obj).length > 0) return true;
  for (const k of Object.getOwnPropertyNames(obj)) {
    const desc = Object.getOwnPropertyDescriptor(obj, k);
    if (!desc || !('value' in desc) || !desc.enumerable) return true;
  }
  return false;
}

function isCleanPlainArray(arr) {
  if (Object.getPrototypeOf(arr) !== Array.prototype) return false;
  if (Object.getOwnPropertySymbols(arr).length > 0) return false;
  for (const k of Object.getOwnPropertyNames(arr)) {
    if (k === 'length') continue;
    const desc = Object.getOwnPropertyDescriptor(arr, k);
    if (!desc || !('value' in desc) || !desc.enumerable) return false;
    const idx = Number(k);
    if (!Number.isInteger(idx) || idx < 0 || idx >= arr.length || String(idx) !== k) {
      return false;
    }
  }
  for (let i = 0; i < arr.length; i++) {
    if (!Object.hasOwn(arr, i) && String(i) in arr) {
      return false;
    }
  }
  return true;
}

function cloneCleanUint8OrBuffer(val) {
  const proto = Object.getPrototypeOf(val);
  const isBuf = Buffer.isBuffer(val) && proto === Buffer.prototype;
  const isRawU8 = !Buffer.isBuffer(val) && proto === Uint8Array.prototype;
  if (!isBuf && !isRawU8) return val;
  if (Object.getOwnPropertySymbols(val).length > 0) return val;
  const byteLength = TYPED_ARRAY_BYTE_LENGTH.call(val);
  if (Object.getOwnPropertyNames(val).length !== byteLength) return val;
  const ab = TYPED_ARRAY_BUFFER.call(val);
  if (ab.detached) return val;
  const byteOffset = TYPED_ARRAY_BYTE_OFFSET.call(val);
  const view = new Uint8Array(ab, byteOffset, byteLength);
  if (isBuf) {
    const copy = Buffer.allocUnsafe(byteLength);
    copy.set(view);
    return copy;
  }
  const copy = new Uint8Array(byteLength);
  copy.set(view);
  return copy;
}

function isPathInsideDir(candidatePath, baseDir) {
  if (typeof candidatePath !== 'string' || !path.isAbsolute(candidatePath) || !baseDir) return false;
  const resolvedBase = path.resolve(baseDir);
  const resolvedCandidate = path.resolve(candidatePath);
  return resolvedCandidate === resolvedBase || resolvedCandidate.startsWith(resolvedBase + path.sep);
}

function rebasePathValue(val, origRepo, mutRepo, origRepoReal = null, seen = new WeakMap()) {
  if (typeof val === 'string') {
    if (isPathInsideDir(val, origRepo)) {
      const rel = path.relative(origRepo, path.resolve(val));
      return rel ? path.join(mutRepo, rel) : mutRepo;
    }
    if (origRepoReal && origRepoReal !== origRepo && isPathInsideDir(val, origRepoReal)) {
      const rel = path.relative(origRepoReal, path.resolve(val));
      return rel ? path.join(mutRepo, rel) : mutRepo;
    }
    return val;
  }
  if (!val || typeof val !== 'object') {
    return val;
  }
  if (types.isProxy(val)) {
    return val;
  }
  if (ArrayBuffer.isView(val)) {
    if (types.isUint8Array(val)) {
      return cloneCleanUint8OrBuffer(val);
    }
    return val;
  }
  if (Array.isArray(val)) {
    if (!isCleanPlainArray(val)) {
      return val;
    }
    if (seen.has(val)) return seen.get(val);
    const out = new Array(val.length);
    seen.set(val, out);
    for (let i = 0; i < val.length; i++) {
      const desc = Object.getOwnPropertyDescriptor(val, i);
      if (desc === undefined) {
        out[i] = undefined;
        continue;
      }
      out[i] = rebasePathValue(desc.value, origRepo, mutRepo, origRepoReal, seen);
    }
    return out;
  }
  const proto = Object.getPrototypeOf(val);
  if (proto !== Object.prototype && proto !== null) {
    return val;
  }
  if (hasUnsafeOwnProps(val)) {
    return val;
  }
  if (seen.has(val)) return seen.get(val);
  const out = proto === null ? Object.create(null) : {};
  seen.set(val, out);
  for (const k of Object.keys(val)) {
    const desc = Object.getOwnPropertyDescriptor(val, k);
    if (!desc || !('value' in desc) || !desc.enumerable) continue;
    setOwnDataProp(out, k, rebasePathValue(desc.value, origRepo, mutRepo, origRepoReal, seen));
  }
  return out;
}

/**
 * Clone `compliantCtx.repoRoot` into `mutDir` and produce a fresh mutated context
 * with `repoRoot` pointed at the clone, stripping any repo-internal overrides under
 * `discoverTargets`-managed keys (so `discoverTargets(mutRepo)` always resolves from
 * the mutated repo without shadowing!) while rebasing custom metadata paths (such as
 * `targets.gitFixture`).
 *
 * Accepts either:
 * - `cloneMutatedRepoContext(compliantCtx, mutDir, mutateFn, { subdirName })`
 * - `cloneMutatedRepoContext(compliantCtx, mutDir, subdirName)`
 */
export async function cloneMutatedRepoContext(compliantCtx, mutDir, mutateFnOrSubdir = null, opts = {}) {
  const subdirName = typeof mutateFnOrSubdir === 'string'
    ? mutateFnOrSubdir
    : (opts?.subdirName || 'repo');
  const mutateFn = typeof mutateFnOrSubdir === 'function' ? mutateFnOrSubdir : null;

  const origRepo = compliantCtx?.repoRoot ? path.resolve(compliantCtx.repoRoot) : null;
  if (!origRepo || !fs.existsSync(origRepo)) {
    throw new Error(`cloneMutatedRepoContext requires existing compliantCtx.repoRoot (got: ${compliantCtx?.repoRoot})`);
  }
  const origRepoReal = fs.realpathSync(origRepo);
  const isInOrigRepo = (p) => isPathInsideDir(p, origRepo) || (origRepoReal !== origRepo && isPathInsideDir(p, origRepoReal));

  const mutRepo = cloneFixtureDir(origRepo, mutDir, subdirName);
  const rawOrigTargets = compliantCtx.targets;
  let cleanedTargets;

  if (rawOrigTargets !== undefined && rawOrigTargets !== null && !isPlainObject(rawOrigTargets)) {
    // Preserve non-plain / proxied targets untouched so resolveAndValidateMutationContext rejects them
    cleanedTargets = rawOrigTargets;
  } else {
    const origTargets = rawOrigTargets ?? {};
    cleanedTargets = {};

    for (const sym of Object.getOwnPropertySymbols(origTargets)) {
      const desc = Object.getOwnPropertyDescriptor(origTargets, sym);
      if (desc) Object.defineProperty(cleanedTargets, sym, desc);
    }

    for (const key of Object.getOwnPropertyNames(origTargets)) {
      const desc = Object.getOwnPropertyDescriptor(origTargets, key);
      if (!desc) continue;
      if (!('value' in desc) || !desc.enumerable) {
        // Preserve accessor / non-enumerable properties untouched so validation rejects them
        Object.defineProperty(cleanedTargets, key, desc);
        continue;
      }
      const val = desc.value;
      if (key === 'repoRoot') {
        // Never allow targets.repoRoot (null, undefined, or stale) to shadow mutRepo
        continue;
      }
      if (DISCOVERED_REPO_TARGET_KEYS.has(key)) {
        // Drop repo-internal and null/undefined overrides so discoverTargets(mutRepo) discovers freshly
        if (val != null && !isInOrigRepo(val)) {
          setOwnDataProp(cleanedTargets, key, rebasePathValue(val, origRepo, mutRepo, origRepoReal));
        }
        continue;
      }
      if (DISCOVERED_REPO_MAP_KEYS.has(key)) {
        if (val === null || val === undefined) {
          continue;
        }
        if (!isPlainObject(val) || hasUnsafeOwnProps(val)) {
          setOwnDataProp(cleanedTargets, key, val);
          continue;
        }
        const kept = {};
        for (const subKey of Object.keys(val)) {
          const subDesc = Object.getOwnPropertyDescriptor(val, subKey);
          if (!subDesc || !('value' in subDesc) || !subDesc.enumerable) continue;
          const subVal = subDesc.value;
          // Strip per-key null/undefined so they can never shadow discovered mutated paths
          if (subVal === null || subVal === undefined) {
            continue;
          }
          if (typeof subVal === 'string') {
            if (!isInOrigRepo(subVal)) setOwnDataProp(kept, subKey, subVal);
          } else {
            const dirDesc = isPlainObject(subVal) && !hasUnsafeOwnProps(subVal)
              ? Object.getOwnPropertyDescriptor(subVal, 'dir')
              : null;
            if (dirDesc && 'value' in dirDesc && dirDesc.enumerable && typeof dirDesc.value === 'string') {
              if (!isInOrigRepo(dirDesc.value)) {
                setOwnDataProp(kept, subKey, rebasePathValue(subVal, origRepo, mutRepo, origRepoReal));
              }
            } else {
              // Partial/custom entry (e.g. apps.<id> lacking .dir): recursively rebase ALL origRepo paths
              setOwnDataProp(kept, subKey, rebasePathValue(subVal, origRepo, mutRepo, origRepoReal));
            }
          }
        }
        if (Object.keys(kept).length > 0) {
          setOwnDataProp(cleanedTargets, key, kept);
        }
        continue;
      }
      setOwnDataProp(cleanedTargets, key, rebasePathValue(val, origRepo, mutRepo, origRepoReal));
    }
  }

  const mutCtx = {
    ...compliantCtx,
    repoRoot: mutRepo,
    targets: cleanedTargets,
  };

  if (mutateFn) {
    const maybeResult = await mutateFn(mutRepo, mutCtx);
    if (maybeResult && typeof maybeResult === 'object') {
      if ('ctx' in maybeResult) {
        return { repoRoot: mutRepo, ...maybeResult };
      }
      return { ctx: maybeResult, repoRoot: mutRepo };
    }
  }

  return { ctx: mutCtx, repoRoot: mutRepo };
}

/**
 * Base mutation plugin hook for Phase 4 of `self-test/harness.mjs`.
 * Domain suite mutation modules (`core_mutations.mjs`, `apps_mutations.mjs`,
 * `viewers_mutations.mjs`, `e2e_mutations.mjs`) dropped in by E2E-2A/2B/2C/2D
 * return `{ id, suite, targetTestIds, description, apply: async (compliantCtx, mutDir) => ({ ctx, cleanup? }) }`.
 */
export function getMutations() {
  return [];
}
