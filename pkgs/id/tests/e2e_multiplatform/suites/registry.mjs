import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import {
  ALL_FEATURE_IDS,
  CANONICAL_SUITES,
  CANONICAL_TIERS,
} from '../lib/targets.mjs';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const SUITE_DIRS = Object.freeze(['tier1_2', 'tier3', 'tier4']);
const CANONICAL_SUITE_SET = new Set(CANONICAL_SUITES);
const CANONICAL_TIER_SET = new Set(CANONICAL_TIERS);

/**
 * Strictly validate a single test definition object returned by `getTests()`.
 */
export function validateTestDefinition(test, filePath, seenIds) {
  if (!test || typeof test !== 'object') {
    throw new Error(`Invalid test entry in ${filePath}: expected object`);
  }
  if (typeof test.id !== 'string' || test.id.trim().length === 0) {
    throw new Error(`Invalid test in ${filePath}: missing non-empty string "id"`);
  }
  if (seenIds.has(test.id)) {
    throw new Error(`Duplicate test id "${test.id}" found in ${filePath} (already defined in ${seenIds.get(test.id)})`);
  }
  seenIds.set(test.id, filePath);

  if (!CANONICAL_TIER_SET.has(test.tier)) {
    throw new Error(`Invalid tier ${JSON.stringify(test.tier)} for test "${test.id}" in ${filePath}; expected one of [1, 2, 3, 4]`);
  }
  if (!CANONICAL_SUITE_SET.has(test.suite)) {
    throw new Error(
      `Invalid suite ${JSON.stringify(test.suite)} for test "${test.id}" in ${filePath}; expected one of: ${CANONICAL_SUITES.join(', ')}`,
    );
  }
  if (
    !Array.isArray(test.features)
    || test.features.length === 0
    || test.features.some((f) => !Number.isInteger(f) || f < 1 || f > 73)
  ) {
    throw new Error(
      `Invalid features ${JSON.stringify(test.features)} for test "${test.id}" in ${filePath}; must be non-empty array of integers in 1..73`,
    );
  }
  if (typeof test.title !== 'string' || test.title.trim().length === 0) {
    throw new Error(`Invalid title for test "${test.id}" in ${filePath}: expected non-empty string`);
  }
  if (test.edgeCases !== undefined && (!Array.isArray(test.edgeCases) || test.edgeCases.some((e) => typeof e !== 'string'))) {
    throw new Error(`Invalid edgeCases for test "${test.id}" in ${filePath}: expected string[]`);
  }
  if (test.tags !== undefined && (!Array.isArray(test.tags) || test.tags.some((t) => typeof t !== 'string'))) {
    throw new Error(`Invalid tags for test "${test.id}" in ${filePath}: expected string[]`);
  }
  if (typeof test.run !== 'function') {
    throw new Error(`Invalid run handler for test "${test.id}" in ${filePath}: expected async function`);
  }

  return {
    id: test.id,
    tier: test.tier,
    suite: test.suite,
    features: [...test.features],
    edgeCases: Array.isArray(test.edgeCases) ? [...test.edgeCases] : [],
    title: test.title,
    tags: Array.isArray(test.tags) ? [...test.tags] : [],
    sourceFile: filePath,
    run: test.run,
  };
}

/**
 * Auto-discover all `*.suite.mjs` files under `suites/{tier1_2,tier3,tier4}/`
 * in deterministic alphabetical order and strictly validate every test definition.
 */
export async function discoverSuites({ suitesRoot = __dirname } = {}) {
  const suites = [];
  const tests = [];
  const seenIds = new Map();

  for (const dirName of SUITE_DIRS) {
    const dirPath = path.join(suitesRoot, dirName);
    if (!fs.existsSync(dirPath) || !fs.statSync(dirPath).isDirectory()) {
      continue;
    }

    const files = fs.readdirSync(dirPath)
      .filter((f) => f.endsWith('.suite.mjs'))
      .sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));

    for (const filename of files) {
      const fullPath = path.join(dirPath, filename);
      const mod = await import(pathToFileURL(fullPath).href);

      if (!mod.suiteMeta || typeof mod.suiteMeta !== 'object') {
        throw new Error(`Suite module ${fullPath} must export "suiteMeta" object`);
      }
      if (typeof mod.getTests !== 'function') {
        throw new Error(`Suite module ${fullPath} must export "getTests()" function`);
      }

      const rawTests = await mod.getTests();
      if (!Array.isArray(rawTests)) {
        throw new Error(`Suite module ${fullPath} getTests() must return an array`);
      }

      const validated = rawTests.map((t) => validateTestDefinition(t, fullPath, seenIds));
      suites.push({
        file: fullPath,
        dir: dirName,
        meta: mod.suiteMeta,
        testCount: validated.length,
      });
      tests.push(...validated);
    }
  }

  return { suites, tests };
}

/**
 * Filter discovered tests by tier(s), suite(s), and/or test ID/title substrings.
 */
export function filterTests(tests, { tiers = [], suites = [], testFilters = [] } = {}) {
  const tierSet = tiers.length > 0 ? new Set(tiers.map(Number)) : null;
  const suiteSet = suites.length > 0 ? new Set(suites) : null;
  const loweredFilters = testFilters.map((f) => String(f).toLowerCase());

  return tests.filter((t) => {
    if (tierSet && !tierSet.has(t.tier)) return false;
    if (suiteSet && !suiteSet.has(t.suite)) return false;
    if (loweredFilters.length > 0) {
      const idLow = t.id.toLowerCase();
      const titleLow = t.title.toLowerCase();
      const matched = loweredFilters.some((q) => idLow.includes(q) || titleLow.includes(q));
      if (!matched) return false;
    }
    return true;
  });
}

/**
 * Compute covered vs missing feature IDs across the 73-feature inventory.
 */
export function computeFeatureCoverage(tests) {
  const coveredSet = new Set();
  for (const t of tests) {
    for (const f of t.features) coveredSet.add(f);
  }
  const covered = [...coveredSet].sort((a, b) => a - b);
  const missing = ALL_FEATURE_IDS.filter((f) => !coveredSet.has(f));
  return {
    totalInventory: ALL_FEATURE_IDS.length,
    coveredCount: covered.length,
    covered,
    missing,
  };
}
