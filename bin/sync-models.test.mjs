// Tests for sync-models' parseJsonc config reader (#704).
// Run: node --test bin/sync-models.test.mjs
//
// sync-models.mjs is a top-level script (it runs the sync on import), so
// the function under test is extracted from the source and evaluated —
// the same verbatim-extraction method that reproduced #704 in triage.
// If parseJsonc's declaration shape changes, this extraction fails loudly
// rather than silently testing nothing.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const binDir = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(binDir, 'sync-models.mjs'), 'utf-8');

function extractFunction(name) {
  const start = source.indexOf(`function ${name}(`);
  assert.notEqual(start, -1, `${name} not found in sync-models.mjs`);
  const end = source.indexOf('\n}\n', start);
  assert.notEqual(end, -1, `${name} body not terminated as expected`);
  return source.slice(start, end + 3);
}

const { parseJsonc, parseJsoncTree, removeJsoncPath } = new Function(
  `${extractFunction('parseJsonc')}\n` +
  `${extractFunction('parseJsoncTree')}\n` +
  `${extractFunction('removeJsoncPath')}\n` +
  'return { parseJsonc, parseJsoncTree, removeJsoncPath };',
)();

const loadPolicyStart = source.indexOf('function loadPolicy() {');
assert.notEqual(loadPolicyStart, -1, 'loadPolicy not found in sync-models.mjs');
const loadPolicyEnd = source.indexOf('\n}\n', loadPolicyStart);
assert.notEqual(loadPolicyEnd, -1, 'loadPolicy body not terminated as expected');
const loadPolicyFactory = new Function(
  'fs',
  'POLICY_PATH',
  `${source.slice(loadPolicyStart, loadPolicyEnd + 3)}\nreturn loadPolicy;`,
);

const resolvePolicyPathStart = source.indexOf('function resolvePolicyPath(');
assert.notEqual(resolvePolicyPathStart, -1, 'resolvePolicyPath not found in sync-models.mjs');
const resolvePolicyPathEnd = source.indexOf('\n}\n', resolvePolicyPathStart);
assert.notEqual(resolvePolicyPathEnd, -1, 'resolvePolicyPath body not terminated as expected');
const resolvePolicyPath = new Function(
  'path',
  `${source.slice(resolvePolicyPathStart, resolvePolicyPathEnd + 3)}\nreturn resolvePolicyPath;`,
)(path);

const compareVersionsStart = source.indexOf('const compareVersions = (a, b) => {');
assert.notEqual(compareVersionsStart, -1, 'compareVersions not found in sync-models.mjs');
const allowedModelIdsStart = source.indexOf('function allowedModelIds(');
assert.notEqual(allowedModelIdsStart, -1, 'allowedModelIds not found in sync-models.mjs');
const allowedModelIdsEnd = source.indexOf('\n}\n', allowedModelIdsStart);
assert.notEqual(allowedModelIdsEnd, -1, 'allowedModelIds body not terminated as expected');
const allowedModelIds = new Function(
  `${source.slice(compareVersionsStart, allowedModelIdsEnd + 3)}\nreturn allowedModelIds;`,
)();

const loadPolicyFrom = policy => loadPolicyFactory(
  { existsSync: () => true, readFileSync: () => JSON.stringify(policy) },
  'test-policy.json',
)();

test('parses a config with a multi-line block comment', () => {
  const config = parseJsonc(`{
    /* multi
       line
       comment */
    "a": 1
  }`);
  assert.deepEqual(config, { a: 1 });
});

test('parses a string containing " // " verbatim', () => {
  const config = parseJsonc(`{
    "url": "https://example.com // path",
    "a": 1
  }`);
  assert.equal(config.url, 'https://example.com // path');
  assert.equal(config.a, 1);
});

test('parses a string containing ", ]" without corrupting it', () => {
  const config = parseJsonc(`{
    "note": "x, ]",
    "a": 1
  }`);
  assert.equal(config.note, 'x, ]');
});

test('parses a string containing ", }" without corrupting it', () => {
  const config = parseJsonc(`{ "note": "x, }", "a": 1 }`);
  assert.equal(config.note, 'x, }');
});

test('still tolerates trailing commas and // line comments', () => {
  const config = parseJsonc(`{
    // a line comment
    "a": 1,
    "list": [1, 2,],
  }`);
  assert.deepEqual(config, { a: 1, list: [1, 2] });
});

test('still throws on a genuinely malformed config', () => {
  assert.throws(() => parseJsonc('{ "a": }'));
  assert.throws(() => parseJsonc('{ "a": 1'));
});

for (const family of ['constructor', '__proto__', 'toString', 'hasOwnProperty']) {
  test(`rejects inherited family name ${JSON.stringify(family)} in provider keep list`, () => {
    const policy = {
      families: { known: '^model-(\\d+)$' },
      providers: { example: { keep: [family] } },
    };
    assert.throws(
      () => loadPolicyFrom(policy),
      error => error.message === `sync-models.policy.json: example keeps unknown family "${family}"`,
    );
  });
}

const inlineCommentCases = [
  ['after the comma', `{
  "remove": true, // keep this comment
  "keep": true
}`],
  ['after a last-member value', `{
  "remove": true // keep this comment
}`],
  ['between the value and comma', `{
  "remove": true /* keep this comment */,
  "keep": true
}`],
  ['before a comma on the next line', `{
  "remove": true // keep this comment
  ,
  "keep": true
}`],
];

for (const [placement, text] of inlineCommentCases) {
  test(`refuses to remove a member with an inline comment ${placement}`, () => {
    assert.throws(
      () => removeJsoncPath(text, ['remove']),
      error => error.name === 'JsoncCommentRemovalError' &&
        /remove.*inline comment/i.test(error.message),
    );
  });
}


test('a family pattern without capture group 1 does not select an id or throw', () => {
  const policy = { families: { plain: '^plain-model$' } };
  assert.deepEqual(
    allowedModelIds(policy, { keep: ['plain'] }, ['plain-model']),
    new Set(),
  );
});

test('a non-participating optional capture does not prevent participating ids from selection', () => {
  const policy = { families: { versioned: '^(?:model-(\\d+)|stable)$' } };
  assert.deepEqual(
    allowedModelIds(policy, { keep: ['versioned'] }, ['stable', 'model-2']),
    new Set(['model-2']),
  );
});

test('a non-numeric version capture is excluded deterministically in both input orders (#6893)', () => {
  // Oracle: permutation invariance — the returned set must not depend
  // on enumeration order, and a NaN-component capture never wins.
  const policy = { families: { suffixed: '^model-([0-9]+-[a-z0-9]+)$' } };
  const forward = allowedModelIds(policy, { keep: ['suffixed'] }, ['model-2-1', 'model-2-beta']);
  const reversed = allowedModelIds(policy, { keep: ['suffixed'] }, ['model-2-beta', 'model-2-1']);
  assert.deepEqual(forward, new Set(['model-2-1']));
  assert.deepEqual(reversed, forward);
});

test('a family whose only candidates have non-numeric captures selects nothing (#6893)', () => {
  const policy = { families: { suffixed: '^model-([0-9]+-[a-z0-9]+)$' } };
  assert.deepEqual(
    allowedModelIds(policy, { keep: ['suffixed'] }, ['model-2-beta', 'model-2-alpha']),
    new Set(),
  );
  assert.deepEqual(
    allowedModelIds(policy, { keep: ['suffixed'] }, ['model-2-alpha', 'model-2-beta']),
    new Set(),
  );
});

test('allowedModelIds returns the same set for every permutation of the same ids (#6893)', () => {
  const policy = { families: { suffixed: '^model-([0-9]+-[a-z0-9]+)$' } };
  const ids = ['model-2-1', 'model-2-beta', 'model-3-0'];
  const permutations = [
    ids,
    [ids[0], ids[2], ids[1]],
    [ids[1], ids[0], ids[2]],
    [ids[1], ids[2], ids[0]],
    [ids[2], ids[0], ids[1]],
    [ids[2], ids[1], ids[0]],
  ];
  for (const permutation of permutations) {
    assert.deepEqual(
      allowedModelIds(policy, { keep: ['suffixed'] }, permutation),
      new Set(['model-3-0']),
    );
  }
});

test('shipped-policy control: families select the same newest model in both input orders (#6893)', () => {
  const policyPath = path.join(binDir, 'sync-models.policy.json');
  const shippedPolicy = JSON.parse(fs.readFileSync(policyPath, 'utf-8'));
  const ids = ['gemini-1-flash', 'gemini-2-flash', 'gemini-1.5-flash'];
  const forward = allowedModelIds(shippedPolicy, { keep: ['gemini-flash'] }, ids);
  const reversed = allowedModelIds(shippedPolicy, { keep: ['gemini-flash'] }, [...ids].reverse());
  assert.deepEqual(forward, new Set(['gemini-2-flash']));
  assert.deepEqual(reversed, forward);
});

test('shipped policy still loads unchanged and known families select the newest model', () => {
  const policyPath = path.join(binDir, 'sync-models.policy.json');
  const shippedPolicy = JSON.parse(fs.readFileSync(policyPath, 'utf-8'));
  const loadShippedPolicy = loadPolicyFactory(fs, policyPath);
  const loadedPolicy = loadShippedPolicy();

  assert.deepEqual(loadedPolicy, shippedPolicy);
  assert.deepEqual(
    allowedModelIds(
      loadedPolicy,
      { keep: ['gemini-flash'] },
      ['gemini-1-flash', 'gemini-2-flash'],
    ),
    new Set(['gemini-2-flash']),
  );
});

test('policy path stays repo-local when the script is in the checkout', () => {
  const selected = resolvePolicyPath({
    scriptDir: '/home/alice/code/bin',
    homeDir: '/home/alice',
    env: {},
    existsSync: candidate => candidate === '/home/alice/code/bin/sync-models.policy.json',
  });
  assert.equal(selected, '/home/alice/code/bin/sync-models.policy.json');
});

test('store-like script layout falls back to the deployed checkout policy', () => {
  const selected = resolvePolicyPath({
    scriptDir: '/nix/store/abc-sync-models/bin',
    homeDir: '/home/alice',
    env: {},
    existsSync: candidate => candidate === '/home/alice/code/bin/sync-models.policy.json',
  });
  assert.equal(selected, '/home/alice/code/bin/sync-models.policy.json');
});

test('explicit policy path wins over inferred locations', () => {
  const selected = resolvePolicyPath({
    scriptDir: '/nix/store/abc-sync-models/bin',
    homeDir: '/home/alice',
    env: { SYNC_MODELS_POLICY_PATH: '/etc/opencode/sync-models.policy.json' },
    existsSync: () => false,
  });
  assert.equal(selected, '/etc/opencode/sync-models.policy.json');
});

test('missing policy is an error instead of permissive empty defaults', () => {
  assert.throws(
    () => resolvePolicyPath({
      scriptDir: '/nix/store/abc-sync-models/bin',
      homeDir: '/home/alice',
      env: {},
      existsSync: () => false,
    }),
    /sync-models.policy.json not found/,
  );
  const loadMissingPolicy = loadPolicyFactory(
    { existsSync: () => false, readFileSync: () => assert.fail('must not read a missing policy') },
    '/missing/sync-models.policy.json',
  );
  assert.throws(() => loadMissingPolicy(), /sync-models.policy.json not found/);
});

test('removes a comment-free member and leaves parseable JSONC', () => {
  const output = removeJsoncPath(`{
  "remove": true,
  "keep": true
}`, ['remove']);
  assert.deepEqual(parseJsonc(output), { keep: true });
  assert.equal(parseJsoncTree(output).members.length, 1);
});

test('keeps a standalone comment when removing the following member', () => {
  const output = removeJsoncPath(`{
  // standalone note
  "remove": true,
  "keep": true
}`, ['remove']);
  assert.match(output, /\/\/ standalone note/);
  assert.deepEqual(parseJsonc(output), { keep: true });
});

// Strict argv validation (#3297): unknown arguments are a usage error,
// reported before any fetch/discovery/write. These probes run the real
// script with an isolated HOME and an explicit OPENCODE_CONFIG_PATH so the
// temp target config — never the live config — is the only write candidate.
const scriptPath = path.join(binDir, 'sync-models.mjs');

function runWithTempConfig(args, before = '{\n  // temp probe config\n  "provider": {}\n}\n') {
  const tmpHome = fs.mkdtempSync(path.join(os.tmpdir(), 'sync-models-test-home-'));
  const configPath = path.join(tmpHome, 'opencode.jsonc');
  fs.writeFileSync(configPath, before);
  const result = spawnSync(process.execPath, [scriptPath, ...args], {
    encoding: 'utf-8',
    timeout: 60000,
    env: {
      ...process.env,
      HOME: tmpHome,
      OPENCODE_CONFIG_PATH: configPath,
    },
  });
  const after = fs.readFileSync(configPath, 'utf-8');
  const backupExists = fs.existsSync(`${configPath}.backup`);
  fs.rmSync(tmpHome, { recursive: true, force: true });
  return { result, before, after, backupExists };
}

test('rejects --bogus-flag non-zero and leaves the target config byte-identical', () => {
  const { result, before, after, backupExists } = runWithTempConfig(['--bogus-flag']);
  assert.notEqual(result.status, 0);
  assert.match(`${result.stderr}${result.stdout}`, /--bogus-flag/);
  assert.equal(after, before);
  assert.equal(backupExists, false);
});

test('rejects typo --dry-rnu non-zero, names it, and leaves the target config byte-identical', () => {
  const { result, before, after, backupExists } = runWithTempConfig(['--dry-rnu']);
  assert.notEqual(result.status, 0);
  assert.match(`${result.stderr}${result.stdout}`, /--dry-rnu/);
  assert.equal(after, before);
  assert.equal(backupExists, false);
});

test('rejects a positional argument non-zero and leaves the target config byte-identical', () => {
  const { result, before, after, backupExists } = runWithTempConfig(['some-positional']);
  assert.notEqual(result.status, 0);
  assert.match(`${result.stderr}${result.stdout}`, /some-positional/);
  assert.equal(after, before);
  assert.equal(backupExists, false);
});

test('--dry-run still exits 0 writing nothing', () => {
  // The probe carries an _antigravity section (empty): the provider is
  // retired (2026-11-29), so a dry run plans its section's removal from
  // the target config but writes nothing and still exits 0.
  const { result, before, after, backupExists } = runWithTempConfig(
    ['--dry-run'],
    '{\n  // temp probe config\n  "provider": {\n    "_antigravity": {}\n  }\n}\n',
  );
  assert.equal(result.status, 0);
  assert.equal(after, before);
  assert.equal(backupExists, false);
});

// --- #16853: new provider blocks are carried from the tracked default ---

const { planProviderCarries } = new Function(
  `${extractFunction('planProviderCarries')}\nreturn { planProviderCarries };`,
)();

test('planProviderCarries carries a provider the overlay lacks (#16853)', () => {
  const block = { npm: '@ai-sdk/openai-compatible', models: { m: { name: 'M' } } };
  const plan = planProviderCarries([{ 'new-provider': block }], { openai: {} }, []);
  assert.deepEqual(plan.carries, [{ name: 'new-provider', block }]);
  assert.deepEqual(plan.skippedDisabled, []);
  assert.deepEqual(plan.skippedMalformed, []);
});

test('planProviderCarries leaves a provider the overlay already has untouched (#16853)', () => {
  const plan = planProviderCarries(
    [{ openai: { npm: 'tracked-copy' } }],
    { openai: { npm: 'overlay-copy' } },
    [],
  );
  assert.deepEqual(plan.carries, []);
});

test('planProviderCarries never carries a disabled provider (#16853)', () => {
  const plan = planProviderCarries(
    [{ _antigravity: { models: {} }, meta: { models: {} }, 'new-provider': { models: {} } }],
    {},
    ['_antigravity', 'meta'],
  );
  assert.deepEqual(plan.carries.map(c => c.name), ['new-provider']);
  assert.deepEqual(plan.skippedDisabled, ['_antigravity', 'meta']);
});

test('planProviderCarries: the first tracked default wins for a repeated name (#16853)', () => {
  const repoBlock = { npm: 'repo-copy' };
  const plan = planProviderCarries(
    [{ 'new-provider': repoBlock }, { 'new-provider': { npm: 'user-copy' } }],
    {},
    [],
  );
  assert.deepEqual(plan.carries, [{ name: 'new-provider', block: repoBlock }]);
});

test('planProviderCarries reports a non-object block as malformed and never carries it (#16853)', () => {
  const plan = planProviderCarries([{ broken: 'oops', fine: { models: {} } }], {}, []);
  assert.deepEqual(plan.skippedMalformed, ['broken']);
  assert.deepEqual(plan.carries.map(c => c.name), ['fine']);
});

test('a provider block that exists only in the user config is carried into the target config (#16853)', () => {
  const tmpHome = fs.mkdtempSync(path.join(os.tmpdir(), 'sync-models-carry-home-'));
  try {
    const userConfigDir = path.join(tmpHome, '.config', 'opencode');
    fs.mkdirSync(userConfigDir, { recursive: true });
    const fixtureBlock = {
      npm: '@ai-sdk/openai-compatible',
      options: { baseURL: 'http://127.0.0.1:9999/v1' },
      models: { 'fixture-model': { name: 'Fixture' } },
    };
    fs.writeFileSync(path.join(userConfigDir, 'opencode.jsonc'), JSON.stringify({
      provider: {
        'fixture-new-provider': fixtureBlock,
        'fixture-disabled-provider': { npm: '@ai-sdk/openai-compatible', models: {} },
      },
    }, null, 2));
    const targetPath = path.join(tmpHome, 'opencode-runtime.jsonc');
    // The overlay's own disabled list keeps fixture-disabled-provider
    // out of the carry. (The _antigravity section is inert filler here;
    // an apply run removes it as retired.)
    fs.writeFileSync(targetPath, JSON.stringify({
      disabled_providers: ['fixture-disabled-provider'],
      provider: { _antigravity: {} },
    }, null, 2));
    const result = spawnSync(process.execPath, [scriptPath], {
      encoding: 'utf-8',
      timeout: 60000,
      env: { ...process.env, HOME: tmpHome, OPENCODE_CONFIG_PATH: targetPath },
    });
    assert.equal(result.status, 0, result.stderr || result.stdout);
    assert.match(result.stdout, /fixture-new-provider.*carried/);
    const after = parseJsonc(fs.readFileSync(targetPath, 'utf-8'));
    assert.deepEqual(after.provider['fixture-new-provider'], fixtureBlock);
    assert.equal(after.provider['fixture-disabled-provider'], undefined);
    // meta has a block in the repo tracked default but sits in its
    // disabled_providers: the switchboard skip must hold end to end.
    assert.equal(after.provider.meta, undefined);
  } finally {
    fs.rmSync(tmpHome, { recursive: true, force: true });
  }
});


test('a retired provider section is removed from the target config (2026-11-29)', () => {
  const { result, after } = runWithTempConfig(
    [],
    '{\n  "provider": {\n    "_antigravity": {\n      "npm": "@opencode/ai/providers/antigravity",\n      "models": { "m1": { "name": "M1" } }\n    },\n    "openai": {\n      "models": {}\n    }\n  }\n}\n',
  );
  assert.equal(result.status, 0, result.stderr || result.stdout);
  assert.match(result.stdout, /_antigravity.*retired/);
  const parsed = parseJsonc(after);
  assert.equal(parsed.provider._antigravity, undefined);
  assert.ok(parsed.provider.openai, 'a non-retired provider section survives');
});

// --- #2832: shape validation at the parse boundary (design #3068 Phase 2) ---

const { validateConfigShape } = new Function(
  `${extractFunction('validateConfigShape')}\nreturn { validateConfigShape };`,
)();

const editorStart = source.indexOf('const lineIndent');
assert.notEqual(editorStart, -1, 'JSONC tree editor block not found');
const editorEnd = source.indexOf('// Removes the member at', editorStart);
assert.notEqual(editorEnd, -1, 'JSONC tree editor block end not found');
const { setJsoncPath } = new Function(
  `${extractFunction('parseJsoncTree')}\n${source.slice(editorStart, editorEnd)}\nreturn { setJsoncPath };`,
)();

test('validateConfigShape names a scalar provider entry (#2832)', () => {
  assert.throws(
    () => validateConfigShape({ provider: { google: 'oops' } }, 'cfg.jsonc'),
    /invalid config shape in cfg\.jsonc: provider\.google: expected object, got string/,
  );
});

test('validateConfigShape names an array provider entry (#2832)', () => {
  assert.throws(
    () => validateConfigShape({ provider: { google: [1, 2] } }, 'cfg.jsonc'),
    /provider\.google: expected object, got array/,
  );
});

test('validateConfigShape names a scalar models container (#2832)', () => {
  assert.throws(
    () => validateConfigShape({ provider: { google: { models: 'oops' } } }, 'cfg.jsonc'),
    /provider\.google\.models: expected object, got string/,
  );
});

test('validateConfigShape names a wrong-shaped provider container and root (#2832)', () => {
  assert.throws(
    () => validateConfigShape({ provider: 'oops' }, 'cfg.jsonc'),
    /provider: expected object, got string/,
  );
  assert.throws(
    () => validateConfigShape(['oops'], 'cfg.jsonc'),
    /\(root\): expected object, got array/,
  );
});

test('validateConfigShape treats a missing provider key as nothing to sync (#2832)', () => {
  assert.doesNotThrow(() => validateConfigShape({}, 'cfg.jsonc'));
  assert.doesNotThrow(() =>
    validateConfigShape({ provider: { google: { models: { m1: {} } } } }, 'cfg.jsonc'));
});

test('setJsoncPath refuses a non-object intermediate naming the key path (#2832)', () => {
  const text = '{\n  "provider": { "google": "oops" }\n}';
  assert.throws(
    () => setJsoncPath(text, ['provider', 'google', 'models', 'm1'], {}),
    /cannot set provider\/google\/models\/m1: provider\/google is a scalar, expected object/,
  );
  const arrayText = '{\n  "provider": { "google": [1, 2] }\n}';
  assert.throws(
    () => setJsoncPath(arrayText, ['provider', 'google', 'models', 'm1'], {}),
    /provider\/google is a array, expected object|provider\/google is an array, expected object/,
  );
});

test('setJsoncPath well-formed control still inserts the key (#2832)', () => {
  const text = '{\n  "provider": { "google": { "models": {} } }\n}';
  const out = setJsoncPath(text, ['provider', 'google', 'models', 'm1'], { name: 'M1' });
  assert.deepEqual(parseJsonc(out).provider.google.models.m1, { name: 'M1' });
});

test('removeJsoncPath refuses a non-object intermediate naming the key path (#2832)', () => {
  const text = '{\n  "provider": { "google": "oops" }\n}';
  assert.throws(
    () => removeJsoncPath(text, ['provider', 'google', 'models', 'm1']),
    /cannot remove provider\/google\/models\/m1: provider\/google is a scalar, expected object/,
  );
});

// --- #7333: an absent target section is migrated from a legacy id or named
// as skipped - never silently passed over while the run reports in-sync ---

const legacyIdsStart = source.indexOf('const LEGACY_PROVIDER_IDS = {');
assert.notEqual(legacyIdsStart, -1, 'LEGACY_PROVIDER_IDS not found in sync-models.mjs');
const legacyIdsEnd = source.indexOf('};', legacyIdsStart);
assert.notEqual(legacyIdsEnd, -1, 'LEGACY_PROVIDER_IDS not terminated as expected');
const defineValueStart = source.indexOf('const defineValue = ');
assert.notEqual(defineValueStart, -1, 'defineValue not found in sync-models.mjs');
const defineValueEnd = source.indexOf('};', defineValueStart);
assert.notEqual(defineValueEnd, -1, 'defineValue not terminated as expected');
const { resolveTargetProvider } = new Function(
  `${source.slice(defineValueStart, defineValueEnd + 2)}\n` +
  `${source.slice(legacyIdsStart, legacyIdsEnd + 2)}\n` +
  `${extractFunction('resolveTargetProvider')}\n` +
  'return { resolveTargetProvider };',
)();

test('resolveTargetProvider: present target is left untouched (#7333)', () => {
  const config = { provider: { _antigravity: { models: { m1: {} } } } };
  assert.deepEqual(resolveTargetProvider(config, '_antigravity'), { outcome: 'present' });
  assert.deepEqual(Object.keys(config.provider), ['_antigravity']);
});

test('resolveTargetProvider: legacy section migrates onto the renamed target (#7333)', () => {
  const legacy = { models: { 'gemini-x': { name: 'Gemini X' } } };
  const config = { provider: { 'antigravity-direct': legacy } };
  const resolution = resolveTargetProvider(config, '_antigravity');
  assert.equal(resolution.outcome, 'migrated');
  assert.equal(resolution.from, 'antigravity-direct');
  assert.equal(config.provider._antigravity, legacy);
  assert.equal('antigravity-direct' in config.provider, false);
});

test('resolveTargetProvider: target present wins over a legacy section (#7333)', () => {
  const config = { provider: { _antigravity: { models: {} }, 'antigravity-direct': { models: { old: {} } } } };
  assert.deepEqual(resolveTargetProvider(config, '_antigravity'), { outcome: 'present' });
  assert.deepEqual(config.provider['antigravity-direct'], { models: { old: {} } });
});

test('resolveTargetProvider: no target and no legacy is absent, never in sync (#7333)', () => {
  const config = { provider: { openai: { models: {} } } };
  assert.deepEqual(resolveTargetProvider(config, '_antigravity'), { outcome: 'absent' });
  assert.deepEqual(Object.keys(config.provider), ['openai']);
  assert.deepEqual(resolveTargetProvider({}, '_antigravity'), { outcome: 'absent' });
});

// --- #1799: existing entries are reconciled on the full desired state —
// limit.output and variants drift survive no sync, and a converged entry
// records no edits (no write churn). Oracle: the plan for an entry is
// exactly the set of keys whose desired value differs from the entry's
// current value under order-insensitive equality. ---

const { planModelReconciliation } = new Function(
  `${extractFunction('jsonValueEqual')}\n` +
  `${extractFunction('planModelReconciliation')}\n` +
  'return { planModelReconciliation };',
)();

const desiredLimits = { context: 1048576, output: 65536 };
const desiredVariants = {
  high: { options: { reasoning_effort: 'high' } },
  medium: { options: { reasoning_effort: 'medium' } },
};

test('reconciliation corrects output-only drift when context already matches (#1799)', () => {
  const existing = { limit: { context: 1048576, output: 9999 }, variants: desiredVariants };
  assert.deepEqual(planModelReconciliation(existing, desiredLimits, desiredVariants), [
    { key: 'limit', value: desiredLimits },
  ]);
});

test('reconciliation corrects variants drift: a dropped effort is removed and an added one appears (#1799)', () => {
  const existing = { limit: desiredLimits, variants: { low: { options: { reasoning_effort: 'low' } } } };
  assert.deepEqual(planModelReconciliation(existing, desiredLimits, desiredVariants), [
    { key: 'variants', value: desiredVariants },
  ]);
});

test('reconciliation still corrects context drift and a missing limit (#1799)', () => {
  assert.deepEqual(
    planModelReconciliation({ limit: { context: 1, output: 65536 }, variants: desiredVariants }, desiredLimits, desiredVariants),
    [{ key: 'limit', value: desiredLimits }],
  );
  assert.deepEqual(
    planModelReconciliation({ variants: desiredVariants }, desiredLimits, desiredVariants),
    [{ key: 'limit', value: desiredLimits }],
  );
});

test('reconciliation adds variants to an entry that has none (#1799)', () => {
  const existing = { limit: desiredLimits };
  assert.deepEqual(planModelReconciliation(existing, desiredLimits, desiredVariants), [
    { key: 'variants', value: desiredVariants },
  ]);
});

test('reconciliation plans both updates when limit and variants both drift (#1799)', () => {
  const existing = { limit: { context: 1048576, output: 1 }, variants: {} };
  assert.deepEqual(planModelReconciliation(existing, desiredLimits, desiredVariants), [
    { key: 'variants', value: desiredVariants },
    { key: 'limit', value: desiredLimits },
  ]);
});

test('an already-correct entry plans no updates, whatever the key order (#1799)', () => {
  const existing = {
    limit: { output: 65536, context: 1048576 },
    variants: {
      medium: { options: { reasoning_effort: 'medium' } },
      high: { options: { reasoning_effort: 'high' } },
    },
  };
  assert.deepEqual(planModelReconciliation(existing, desiredLimits, desiredVariants), []);
});

test('an empty desired variants set never strips existing variants (#1799)', () => {
  const existing = { limit: desiredLimits, variants: desiredVariants };
  assert.deepEqual(planModelReconciliation(existing, desiredLimits, {}), []);
});

// #7983 item 1: the language-server catalog response is a parse boundary.
// Shape drift is a named hard error; absence is never an empty model set.
const { parseLiveCatalogBody } = new Function(
  `class LiveCatalogShapeError extends Error {}\n` +
  `${extractFunction('parseLiveCatalogBody')}\n` +
  'return { parseLiveCatalogBody };',
)();

test('a well-formed language-server catalog yields its models (#7983)', () => {
  const models = { 'gemini-x': { displayName: 'Gemini X' } };
  assert.deepEqual(parseLiveCatalogBody({ response: { models } }), models);
});

for (const [label, body, message] of [
  ['null', null, /expected a JSON object, got null/],
  ['array', [], /expected a JSON object, got array/],
  ['scalar', 'ok', /expected a JSON object, got string/],
  ['empty object', {}, /response must be an object, got undefined/],
  ['response array', { response: [] }, /response must be an object, got array/],
  ['models null', { response: { models: null } }, /response\.models must be an object, got null/],
  ['models array', { response: { models: [] } }, /response\.models must be an object, got array/],
  ['models scalar', { response: { models: 3 } }, /response\.models must be an object, got number/],
]) {
  test(`language-server catalog shape drift is a hard error: ${label} (#7983)`, () => {
    assert.throws(() => parseLiveCatalogBody(body), message);
  });
}

// --- #16853: provider blocks present in the tracked default but missing
// from the overlay are carried into the overlay verbatim; a provider the
// overlay already has is never overwritten -----------------------------

const carryExcludedStart = source.indexOf('const PROVIDER_CARRY_EXCLUDED = new Set([');
assert.notEqual(carryExcludedStart, -1, 'PROVIDER_CARRY_EXCLUDED not found in sync-models.mjs');
const carryExcludedEnd = source.indexOf(']);', carryExcludedStart);
assert.notEqual(carryExcludedEnd, -1, 'PROVIDER_CARRY_EXCLUDED not terminated as expected');
const { planProviderCarry } = new Function(
  `${source.slice(legacyIdsStart, legacyIdsEnd + 2)}\n` +
  `${source.slice(carryExcludedStart, carryExcludedEnd + 3)}\n` +
  `${extractFunction('planProviderCarry')}\n` +
  'return { planProviderCarry };',
)();

const { setJsoncRawPath } = new Function(
  `${extractFunction('parseJsoncTree')}\n${source.slice(editorStart, editorEnd)}\nreturn { setJsoncRawPath };`,
)();

test('planProviderCarry carries a provider the overlay lacks (#16853)', () => {
  const plan = planProviderCarry(
    { openai: {} },
    [{ source: 'repo', blocks: { 'new-door': { raw: '{"npm":"x"}', indent: '    ' } } }],
  );
  assert.deepEqual(plan, [{ name: 'new-door', source: 'repo', raw: '{"npm":"x"}', indent: '    ' }]);
});

test('planProviderCarry never carries a provider the overlay already has (#16853)', () => {
  const plan = planProviderCarry(
    { 'new-door': { npm: 'local-edit' } },
    [{ source: 'repo', blocks: { 'new-door': { raw: '{"npm":"tracked"}', indent: '    ' } } }],
  );
  assert.deepEqual(plan, []);
});

test('planProviderCarry resolves repo before user for the same provider (#16853)', () => {
  const plan = planProviderCarry(
    {},
    [
      { source: 'repo', blocks: { shared: { raw: '{"from":"repo"}', indent: '' } } },
      { source: 'user', blocks: { shared: { raw: '{"from":"user"}', indent: '' }, 'user-only': { raw: '{}', indent: '' } } },
    ],
  );
  assert.deepEqual(
    plan.map(c => [c.name, c.source]),
    [['shared', 'repo'], ['user-only', 'user']],
  );
});

test('planProviderCarry excludes the rename-managed ids (#16853)', () => {
  const plan = planProviderCarry(
    {},
    [{ source: 'repo', blocks: {
      _antigravity: { raw: '{}', indent: '' },
      antigravity: { raw: '{}', indent: '' },
      'antigravity-direct': { raw: '{}', indent: '' },
    } }],
  );
  assert.deepEqual(plan, []);
});

test('planProviderCarry treats a missing overlay provider container as empty (#16853)', () => {
  const plan = planProviderCarry(undefined, [
    { source: 'user', blocks: { solo: { raw: '{}', indent: '' } } },
  ]);
  assert.deepEqual(plan.map(c => c.name), ['solo']);
});

test('setJsoncRawPath inserts a raw block byte-for-byte at matching indent (#16853)', () => {
  const overlay = '{\n  // overlay note\n  "provider": {\n    "openai": {}\n  }\n}\n';
  const raw = '{\n      // carried comment\n      "npm": "@ai-sdk/openai-compatible",\n      "models": {\n        "m1": { "name": "M1" }\n      }\n    }';
  const out = setJsoncRawPath(overlay, ['provider', 'antigravity-acp'], raw, '    ');
  assert.ok(out.includes('// overlay note'), 'overlay comments are preserved');
  assert.ok(out.includes(raw), 'the carried block lands byte-for-byte');
  assert.deepEqual(parseJsonc(out).provider['antigravity-acp'], {
    npm: '@ai-sdk/openai-compatible',
    models: { m1: { name: 'M1' } },
  });
});

test('setJsoncRawPath creates the provider container when the overlay has none (#16853)', () => {
  const out = setJsoncRawPath('{\n  "other": true\n}\n', ['provider', 'solo'], '{"npm":"x"}', '    ');
  assert.deepEqual(parseJsonc(out), { other: true, provider: { solo: { npm: 'x' } } });
});

test('setJsoncRawPath refuses a non-object intermediate naming the key path (#16853)', () => {
  const text = '{\n  "provider": "oops"\n}';
  assert.throws(
    () => setJsoncRawPath(text, ['provider', 'solo'], '{}', '    '),
    /cannot set provider\/solo: provider is a scalar, expected object/,
  );
});

// Integration: the real script against an isolated HOME. The user config
// is the tracked default carrying a provider the overlay lacks; the repo
// config (consulted first) cannot carry the probe name, so the carry
// under test is the user-config one.
function runWithTrackedDefault(args, overlayText, userConfigText) {
  const tmpHome = fs.mkdtempSync(path.join(os.tmpdir(), 'sync-models-carry-home-'));
  const configPath = path.join(tmpHome, 'opencode.jsonc');
  fs.writeFileSync(configPath, overlayText);
  const userConfigDir = path.join(tmpHome, '.config', 'opencode');
  fs.mkdirSync(userConfigDir, { recursive: true });
  fs.writeFileSync(path.join(userConfigDir, 'opencode.jsonc'), userConfigText);
  const result = spawnSync(process.execPath, [scriptPath, ...args], {
    encoding: 'utf-8',
    timeout: 60000,
    env: { ...process.env, HOME: tmpHome, OPENCODE_CONFIG_PATH: configPath },
  });
  const after = fs.readFileSync(configPath, 'utf-8');
  fs.rmSync(tmpHome, { recursive: true, force: true });
  return { result, after };
}

const carryOverlay = '{\n  // probe overlay\n  "provider": {\n    "_antigravity": {},\n    "localedit": {\n      "npm": "local-only",\n      "models": {}\n    }\n  }\n}\n';
const carryBlock = '{\n      // the agy ACP bridge door\n      "npm": "@ai-sdk/openai-compatible",\n      "options": {\n        "baseURL": "http://127.0.0.1:18752/v1"\n      },\n      "models": {\n        "gemini-4-hydrogen": {\n          "name": "Gemini 4 Hydrogen"\n        }\n      }\n    }';
const carryUserConfig = `{\n  "provider": {\n    "carryprobe-acp": ${carryBlock},\n    "localedit": {\n      "npm": "tracked-version",\n      "models": {}\n    }\n  }\n}\n`;

test('a tracked-default provider missing from the overlay is carried byte-for-byte and named in the log (#16853)', () => {
  const { result, after } = runWithTrackedDefault([], carryOverlay, carryUserConfig);
  assert.equal(result.status, 0, `${result.stdout}\n${result.stderr}`);
  assert.match(result.stdout, /Carried provider 'carryprobe-acp'/);
  assert.ok(after.includes(carryBlock), 'overlay contains the tracked block byte-for-byte');
  assert.deepEqual(parseJsonc(after).provider['carryprobe-acp'], {
    npm: '@ai-sdk/openai-compatible',
    options: { baseURL: 'http://127.0.0.1:18752/v1' },
    models: { 'gemini-4-hydrogen': { name: 'Gemini 4 Hydrogen' } },
  });
  // The overlay's own block for a provider it already has is untouched.
  assert.match(after, /"localedit": \{\n      "npm": "local-only",/);
  assert.ok(after.includes('// probe overlay'), 'overlay comments are preserved');
});

test('a second run carries nothing and leaves the overlay byte-identical (#16853)', () => {
  const first = runWithTrackedDefault([], carryOverlay, carryUserConfig);
  assert.equal(first.result.status, 0, `${first.result.stdout}\n${first.result.stderr}`);
  const second = runWithTrackedDefault([], first.after, carryUserConfig);
  assert.equal(second.result.status, 0, `${second.result.stdout}\n${second.result.stderr}`);
  assert.doesNotMatch(second.result.stdout, /Carried provider 'carryprobe-acp'/);
  assert.equal(second.after, first.after);
});

test('--dry-run names the carry but writes nothing (#16853)', () => {
  const { result, after } = runWithTrackedDefault(['--dry-run'], carryOverlay, carryUserConfig);
  assert.equal(result.status, 0, `${result.stdout}\n${result.stderr}`);
  assert.match(result.stdout, /Carried provider 'carryprobe-acp'/);
  assert.equal(after, carryOverlay);
});
