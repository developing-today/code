import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

const SCRIPT = fileURLToPath(new URL('./check-opencode-provider-switchboard.mjs', import.meta.url));

function withFixtures(t, { config, providers }) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'opencode-switchboard-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const configPath = path.join(dir, 'opencode.jsonc');
  const providerPath = path.join(dir, 'provider.json');
  fs.writeFileSync(configPath, `${JSON.stringify(config)}\n`);
  fs.writeFileSync(providerPath, `${JSON.stringify(providers)}\n`);
  return { configPath, providerPath };
}

function runCheck(configPath, providerPath, extraArgs = []) {
  return spawnSync(process.execPath, [
    SCRIPT,
    '--config', configPath,
    '--provider-json', providerPath,
    ...extraArgs,
  ], { encoding: 'utf8' });
}

test('matching provider state passes against the real /api/provider data shape', (t) => {
  const { configPath, providerPath } = withFixtures(t, {
    config: { disabled_providers: ['meta', 'google-vertex'] },
    providers: { data: [{ id: 'openai' }, { id: 'groq' }] },
  });

  const result = runCheck(configPath, providerPath);

  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /OK:.*2 disabled provider/);
});

test('a tracked-disabled provider present in the live list fails with a visible alert', (t) => {
  const { configPath, providerPath } = withFixtures(t, {
    config: { disabled_providers: ['meta', 'google-vertex'] },
    providers: { data: [{ id: 'openai' }, { id: 'meta' }] },
  });

  const result = runCheck(configPath, providerPath);

  assert.equal(result.status, 1);
  assert.match(result.stderr, /ALERT:.*meta/);
});

test('malformed provider response fails closed instead of treating it as an empty list', (t) => {
  const { configPath, providerPath } = withFixtures(t, {
    config: { disabled_providers: ['meta'] },
    providers: { data: [{ name: 'Meta' }] },
  });

  const result = runCheck(configPath, providerPath);

  assert.equal(result.status, 2);
  assert.match(result.stderr, /provider.*id/i);
});

test('invalid tracked switchboard fails immediately before a live probe', (t) => {
  const { configPath } = withFixtures(t, {
    config: { not_disabled_providers: [] },
    providers: { data: [{ id: 'openai' }] },
  });
  const result = spawnSync(process.execPath, [
    SCRIPT,
    '--config', configPath,
    '--url', 'not-a-valid-url',
  ], { encoding: 'utf8' });

  assert.equal(result.status, 2);
  assert.match(result.stderr, /disabled_providers array/);
  assert.doesNotMatch(result.stderr, /could not be read/);
});

test('live endpoint failures are marked inconclusive for the watchdog grace window', (t) => {
  const { configPath } = withFixtures(t, {
    config: { disabled_providers: ['meta'] },
    providers: { data: [{ id: 'openai' }] },
  });
  const result = spawnSync(process.execPath, [
    SCRIPT,
    '--config', configPath,
    '--url', 'not-a-valid-url',
  ], { encoding: 'utf8' });

  assert.equal(result.status, 3);
  assert.match(result.stderr, /ERROR:.*could not be read/i);
});

test('unknown arguments are rejected before fixture paths are read', () => {
  const result = spawnSync(process.execPath, [
    SCRIPT,
    '--config', '/missing/config.jsonc',
    '--provider-json', '/missing/provider.json',
    '--bogus',
  ], { encoding: 'utf8' });

  assert.equal(result.status, 2);
  assert.match(result.stderr, /unknown argument.*--bogus/i);
  assert.doesNotMatch(result.stderr, /ENOENT/);
});

test('invocation through a symlink still runs the guard (#23872)', (t) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'opencode-switchboard-link-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const link = path.join(dir, 'switchboard.mjs');
  fs.symlinkSync(SCRIPT, link);
  const result = spawnSync(process.execPath, [link, '--bogus'], { encoding: 'utf8' });
  assert.equal(result.status, 2);
  assert.match(result.stderr, /unknown argument/);
});

test('padded provider IDs and an empty live list fail closed (#23872)', (t) => {
  for (const providers of [
    { data: [{ id: ' meta' }] },
    { data: [{ id: 'openai' }, { id: 'openai' }] },
    { data: [] },
  ]) {
    const { configPath, providerPath } = withFixtures(t, {
      config: { disabled_providers: ['meta'] },
      providers,
    });
    const result = runCheck(configPath, providerPath);
    assert.equal(result.status, 2, JSON.stringify(providers));
    assert.doesNotMatch(result.stdout, /OK:/);
  }
  const { configPath, providerPath } = withFixtures(t, {
    config: { disabled_providers: [' meta'] },
    providers: { data: [{ id: 'openai' }] },
  });
  assert.equal(runCheck(configPath, providerPath).status, 2);
});
