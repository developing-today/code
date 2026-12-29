// Tests for the catalog-model-designations CLI (#32135).
// Run: node --test bin/catalog-model-designations.test.mjs
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const binDir = path.dirname(fileURLToPath(import.meta.url));
const cli = path.join(binDir, 'catalog-model-designations.mjs');

const run = (args) =>
  spawnSync(process.execPath, [cli, ...args], { encoding: 'utf8' });

test('--catalog with no value is a usage error before any file read or network fetch', () => {
  const result = run(['--catalog']);
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /catalog-model-designations: missing value for --catalog/);
});

test('--catalog followed by another option is a usage error, not a remote fetch', () => {
  const result = run(['--catalog', '--json']);
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /catalog-model-designations: missing value for --catalog/);
});

test('--catalog with a path accepts the value and proceeds past argument parsing', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'catalog-test-'));
  const catalog = path.join(dir, 'catalog.json');
  fs.writeFileSync(catalog, '{}', 'utf8');
  try {
    const result = run(['--catalog', catalog]);
    // Parsing accepted the value: any failure now is a config/catalog
    // shape error, never a missing-value usage error.
    assert.ok(!result.stderr.includes('missing value for --catalog'), result.stderr);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
