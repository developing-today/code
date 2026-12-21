import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';

import {
  DEFAULT_PROVIDER_NAME,
  FlagSchemaError,
  MAX_IN_VALUES,
  MAX_JSON_DEPTH,
  computeBucketPercent,
  createFlagStore,
  createFlagStoreFromJson,
  evaluateBulk,
  evaluateFlag,
  formatBulkEvaluationEvents,
  formatEvaluationEvent,
  handleOfrepRequest,
  sha256Hex,
  validateFlagSet,
  type FlagSet,
  type OtelFeatureFlagEvaluationEvent,
} from '../src/index.ts';

function sampleFlagSet(): FlagSet {
  return {
    schemaVersion: '1.0',
    metadata: { environment: 'staging', revision: 42 },
    flags: {
      'new-checkout': {
        type: 'boolean',
        state: 'ENABLED',
        variants: { on: true, off: false },
        defaultVariant: 'off',
        disabledVariant: 'off',
        metadata: { owner: 'fleet' },
        targeting: [
          {
            id: 'staff-allowlist',
            conditions: [
              { attribute: 'email', op: 'endsWith', value: '@developing.today' },
            ],
            variant: 'on',
          },
          {
            id: 'beta-tenants',
            conditions: [
              { attribute: 'tenant', op: 'in', value: ['alpha', 'canary'] },
            ],
            variant: 'on',
          },
          {
            id: 'canary-split',
            salt: '2026-q4',
            conditions: [
              { attribute: 'region', op: 'neq', value: 'blocked' },
            ],
            rollout: [
              { variant: 'on', percentage: 25 },
              { variant: 'off', percentage: 75 },
            ],
          },
        ],
      },
      'welcome-banner': {
        type: 'string',
        state: 'ENABLED',
        variants: {
          classic: 'Welcome back',
          modern: 'Hello, explorer',
        },
        defaultVariant: 'classic',
      },
      'rate-limit': {
        type: 'number',
        state: 'ENABLED',
        variants: { standard: 60, elevated: 240 },
        defaultVariant: 'standard',
        targeting: [
          {
            id: 'prefix-match',
            conditions: [
              { attribute: 'plan', op: 'startsWith', value: 'pro-' },
              { attribute: 'active', op: 'eq', value: true },
            ],
            variant: 'elevated',
          },
        ],
      },
      'ui-theme': {
        type: 'object',
        state: 'ENABLED',
        variants: {
          light: { bg: '#ffffff', fg: '#111111', density: 1 },
          dark: { bg: '#111111', fg: '#f5f5f5', density: 1 },
        },
        defaultVariant: 'light',
      },
      'paused-feature': {
        type: 'boolean',
        state: 'DISABLED',
        variants: { on: true, off: false },
        defaultVariant: 'on',
        disabledVariant: 'off',
      },
    },
  };
}

// ---------------------------------------------------------------------------
// Runtime portability & zero-dependency oracle
// ---------------------------------------------------------------------------

test('src modules contain zero node:* imports and never call Math.random', () => {
  // Oracle: static inspection confirms Workers portability and determinism.
  const srcDir = new URL('../src', import.meta.url);
  const files = readdirSync(srcDir).filter((f) => f.endsWith('.ts'));
  assert.ok(files.length >= 5, 'expected all source modules in src/');

  for (const file of files) {
    const raw = readFileSync(join(srcDir.pathname, file), 'utf8');
    const codeOnly = raw
      .replace(/\/\*[\s\S]*?\*\//g, '')
      .replace(/\/\/.*$/gm, '');
    assert.doesNotMatch(codeOnly, /from\s+['"]node:/, `${file} must not import node:*`);
    assert.doesNotMatch(codeOnly, /\brequire\s*\(/, `${file} must not call require()`);
    assert.doesNotMatch(codeOnly, /\bMath\.random\s*\(/, `${file} must not call Math.random()`);
  }
});

// ---------------------------------------------------------------------------
// SHA-256 & deterministic bucketing
// ---------------------------------------------------------------------------

test('pure SHA-256 matches Node crypto oracle on empty, ASCII, multi-block, and UTF-8 inputs', () => {
  // Oracle: Node.js OpenSSL SHA-256 digest (FIPS 180-4 reference).
  const vectors = [
    '',
    'abc',
    'developing-today:feature-flags:user-42',
    'unicode-🚀-naïve-résumé',
    'a'.repeat(55),
    'a'.repeat(56),
    'a'.repeat(64),
    'a'.repeat(1000),
  ];

  for (const input of vectors) {
    const expected = createHash('sha256').update(input, 'utf8').digest('hex');
    assert.equal(sha256Hex(input), expected, `SHA-256 mismatch for length=${input.length}`);
  }
});

test('computeBucketPercent is deterministic, collision-free, and matches length-prefixed SHA-256 oracle', () => {
  // Oracle: (uint32be(sha256(len:key + len:salt + len:subject)[0..4]) / 2^32) * 100.
  const lp = (s: string) => `${Buffer.byteLength(s, 'utf8')}:${s}`;
  const input = lp('new-checkout') + lp('2026-q4') + lp('user-12345');
  const digest = createHash('sha256').update(input, 'utf8').digest();
  const expected = (digest.readUInt32BE(0) / 0x100000000) * 100;

  const first = computeBucketPercent('new-checkout', '2026-q4', 'user-12345');
  const second = computeBucketPercent('new-checkout', '2026-q4', 'user-12345');

  assert.equal(first, expected);
  assert.equal(second, first);
  assert.ok(first >= 0 && first < 100);

  // Delimiter-collision regression: shifting ":" between salt and subject must hash differently.
  assert.notEqual(
    computeBucketPercent('demo', 'a', 'b:c'),
    computeBucketPercent('demo', 'a:b', 'c'),
  );
  // Multi-byte UTF-8 byte length prefixing matches Node Buffer.byteLength oracle.
  const mbInput = lp('flag-🚀') + lp('salt-é') + lp('u:1');
  const mbExpected = (createHash('sha256').update(mbInput, 'utf8').digest().readUInt32BE(0) / 0x100000000) * 100;
  assert.equal(computeBucketPercent('flag-🚀', 'salt-é', 'u:1'), mbExpected);
});

test('percentage rollout distribution is uniform across 10,000 sequential subjects', () => {
  // Oracle: binomial proportion for p=0.25 over N=10000 (sigma=0.43%; allow +-2.5%).
  const store = createFlagStore({
    schemaVersion: '1.0',
    flags: {
      'exp-rollout': {
        type: 'boolean',
        state: 'ENABLED',
        variants: { on: true, off: false },
        defaultVariant: 'off',
        targeting: [
          {
            id: 'pct-25',
            salt: 'uniformity-check',
            rollout: [
              { variant: 'on', percentage: 25 },
              { variant: 'off', percentage: 75 },
            ],
          },
        ],
      },
    },
  });

  const total = 10_000;
  let onCount = 0;
  for (let i = 0; i < total; i += 1) {
    const res = evaluateFlag(store, 'exp-rollout', { targetingKey: `user-${i}` });
    assert.equal(res.reason, 'SPLIT');
    if (res.value === true) {
      onCount += 1;
    }
  }
  const pct = (onCount / total) * 100;
  assert.ok(pct > 22.5 && pct < 27.5, `expected ~25% rollout, observed ${pct.toFixed(2)}%`);
});

// ---------------------------------------------------------------------------
// Schema validation
// ---------------------------------------------------------------------------

test('validateFlagSet accepts valid flag definitions for all 4 types', () => {
  // Oracle: valid sampleFlagSet passes schema validation with zero errors.
  const res = validateFlagSet(sampleFlagSet());
  assert.equal(res.ok, true);
  assert.equal(res.errors.length, 0);
  if (res.ok) {
    assert.equal(res.value.flags.size, 5);
  }
});

test('validateFlagSet rejects malformed flag keys', () => {
  // Oracle: flag keys must match /^[a-zA-Z0-9][a-zA-Z0-9._-]{0,127}$/ with no "..".
  const badKeys = [
    '',
    'has space',
    'has/slash',
    'foo..bar',
    '.leading-dot',
    '-leading-dash',
    'a'.repeat(129),
    'bad\\backslash',
  ];

  for (const key of badKeys) {
    const res = validateFlagSet({
      schemaVersion: '1.0',
      flags: {
        [key]: {
          type: 'boolean',
          state: 'ENABLED',
          variants: { on: true },
          defaultVariant: 'on',
        },
      },
    });
    assert.equal(res.ok, false, `expected key ${JSON.stringify(key)} to be rejected`);
  }
});

test('validateFlagSet rejects prototype-pollution keys at every level', () => {
  // Oracle: __proto__, constructor, prototype must be rejected in flag keys,
  // variant keys, targeting attributes, metadata keys, and nested object variants.
  const pollutedFlagKey = JSON.parse(
    '{"schemaVersion":"1.0","flags":{"__proto__":{"type":"boolean","state":"ENABLED","variants":{"on":true},"defaultVariant":"on"}}}',
  );
  assert.equal(validateFlagSet(pollutedFlagKey).ok, false);

  for (const bad of ['__proto__', 'constructor', 'prototype']) {
    const pollutedVariant = JSON.parse(
      `{"schemaVersion":"1.0","flags":{"safe-flag":{"type":"boolean","state":"ENABLED","variants":{"${bad}":true,"off":false},"defaultVariant":"off"}}}`,
    );
    assert.equal(validateFlagSet(pollutedVariant).ok, false, `variant key ${bad} must fail`);

    const pollutedObjectValue = JSON.parse(
      `{"schemaVersion":"1.0","flags":{"obj-flag":{"type":"object","state":"ENABLED","variants":{"a":{"nested":{"${bad}":1}}},"defaultVariant":"a"}}}`,
    );
    assert.equal(validateFlagSet(pollutedObjectValue).ok, false, `object key ${bad} must fail`);

    const pollutedAttr = validateFlagSet({
      schemaVersion: '1.0',
      flags: {
        'attr-flag': {
          type: 'boolean',
          state: 'ENABLED',
          variants: { on: true, off: false },
          defaultVariant: 'off',
          targeting: [
            { conditions: [{ attribute: `user.${bad}.role`, op: 'eq', value: 'admin' }], variant: 'on' },
          ],
        },
      },
    });
    assert.equal(pollutedAttr.ok, false, `targeting attribute ${bad} must fail`);
  }
});

test('validateFlagSet rejects missing defaultVariant and mismatched variant value types', () => {
  // Oracle: defaultVariant must exist in variants; every variant value must match flag type.
  const missingDefault = validateFlagSet({
    schemaVersion: '1.0',
    flags: {
      f: {
        type: 'boolean',
        state: 'ENABLED',
        variants: { on: true },
        defaultVariant: 'off',
      },
    },
  });
  assert.equal(missingDefault.ok, false);

  const mismatchedCases: Array<{ type: FlagSet['flags'][string]['type']; val: unknown }> = [
    { type: 'boolean', val: 'true' },
    { type: 'string', val: 42 },
    { type: 'number', val: '42' },
    { type: 'number', val: Number.NaN },
    { type: 'number', val: Number.POSITIVE_INFINITY },
    { type: 'object', val: ['not', 'plain-object'] },
    { type: 'object', val: null },
  ];

  for (const tc of mismatchedCases) {
    const res = validateFlagSet({
      schemaVersion: '1.0',
      flags: {
        f: {
          type: tc.type,
          state: 'ENABLED',
          variants: { v: tc.val },
          defaultVariant: 'v',
        },
      },
    });
    assert.equal(res.ok, false, `type=${tc.type} val=${String(tc.val)} must fail`);
  }
});

test('validateFlagSet rejects invalid rollout percentages (<0, >100, NaN, sum>100, sum==0)', () => {
  // Oracle: each percentage must be finite in [0, 100], total in (0, 100].
  const invalidRollouts = [
    [{ variant: 'on', percentage: -1 }],
    [{ variant: 'on', percentage: 101 }],
    [{ variant: 'on', percentage: Number.NaN }],
    [{ variant: 'on', percentage: Number.POSITIVE_INFINITY }],
    [{ variant: 'on', percentage: 0 }, { variant: 'off', percentage: 0 }],
    [{ variant: 'on', percentage: 60 }, { variant: 'off', percentage: 41 }],
  ];

  for (const rollout of invalidRollouts) {
    const res = validateFlagSet({
      schemaVersion: '1.0',
      flags: {
        f: {
          type: 'boolean',
          state: 'ENABLED',
          variants: { on: true, off: false },
          defaultVariant: 'off',
          targeting: [{ rollout }],
        },
      },
    });
    assert.equal(res.ok, false, `rollout ${JSON.stringify(rollout)} must fail`);
  }
});

test('validateFlagSet rejects control characters and duplicate rules', () => {
  // Oracle: ASCII control chars [\x00-\x1F\x7F] and duplicate rule ids/signatures are forbidden.
  const controlCharFlag = validateFlagSet({
    schemaVersion: '1.0',
    flags: {
      'ctrl-flag': {
        type: 'string',
        state: 'ENABLED',
        variants: { a: 'hello\nworld' },
        defaultVariant: 'a',
      },
    },
  });
  assert.equal(controlCharFlag.ok, false);

  const dupRuleId = validateFlagSet({
    schemaVersion: '1.0',
    flags: {
      'dup-id': {
        type: 'boolean',
        state: 'ENABLED',
        variants: { on: true, off: false },
        defaultVariant: 'off',
        targeting: [
          { id: 'r1', conditions: [{ attribute: 'tier', op: 'eq', value: 'a' }], variant: 'on' },
          { id: 'r1', conditions: [{ attribute: 'tier', op: 'eq', value: 'b' }], variant: 'on' },
        ],
      },
    },
  });
  assert.equal(dupRuleId.ok, false);

  const dupRuleBody = validateFlagSet({
    schemaVersion: '1.0',
    flags: {
      'dup-body': {
        type: 'boolean',
        state: 'ENABLED',
        variants: { on: true, off: false },
        defaultVariant: 'off',
        targeting: [
          { conditions: [{ attribute: 'tier', op: 'eq', value: 'a' }], variant: 'on' },
          { conditions: [{ attribute: 'tier', op: 'eq', value: 'a' }], variant: 'on' },
        ],
      },
    },
  });
  assert.equal(dupRuleBody.ok, false);
});

test('createFlagStore throws FlagSchemaError on invalid input and createFlagStoreFromJson fails safely', () => {
  // Oracle: typed error contract on invalid flag JSON or schema.
  assert.throws(() => createFlagStore({ schemaVersion: '2.0', flags: {} }), FlagSchemaError);

  const badJson = createFlagStoreFromJson('{not valid json');
  assert.equal(badJson.ok, false);

  const okJson = createFlagStoreFromJson(JSON.stringify(sampleFlagSet()));
  assert.equal(okJson.ok, true);
});

// ---------------------------------------------------------------------------
// Evaluator behavior
// ---------------------------------------------------------------------------

test('evaluator handles STATIC, DISABLED, TARGETING_MATCH, SPLIT, and DEFAULT reasons', () => {
  // Oracle: OFREP evaluation reason state machine.
  const store = createFlagStore(sampleFlagSet());

  const staticRes = evaluateFlag(store, 'welcome-banner', {});
  assert.equal(staticRes.reason, 'STATIC');
  assert.equal(staticRes.value, 'Welcome back');
  assert.equal(staticRes.variant, 'classic');

  const disabledRes = evaluateFlag(store, 'paused-feature', {});
  assert.equal(disabledRes.reason, 'DISABLED');
  assert.equal(disabledRes.value, false);
  assert.equal(disabledRes.variant, 'off');

  const endsWithMatch = evaluateFlag(store, 'new-checkout', {
    targetingKey: 'u1',
    attributes: { email: 'alice@developing.today' },
  });
  assert.equal(endsWithMatch.reason, 'TARGETING_MATCH');
  assert.equal(endsWithMatch.value, true);

  const inMatch = evaluateFlag(store, 'new-checkout', {
    targetingKey: 'u2',
    attributes: { tenant: 'canary' },
  });
  assert.equal(inMatch.reason, 'TARGETING_MATCH');
  assert.equal(inMatch.value, true);

  const compoundMatch = evaluateFlag(store, 'rate-limit', {
    attributes: { plan: 'pro-team', active: true },
  });
  assert.equal(compoundMatch.reason, 'TARGETING_MATCH');
  assert.equal(compoundMatch.value, 240);

  // Missing `region` must NOT match `neq: 'blocked'` (no fail-open).
  const defaultRes = evaluateFlag(store, 'new-checkout', {
    targetingKey: 'u3',
    attributes: {},
  });
  assert.equal(defaultRes.reason, 'DEFAULT');
  assert.equal(defaultRes.value, false);

  const splitRes = evaluateFlag(store, 'new-checkout', {
    targetingKey: 'u4',
    attributes: { region: 'us-east' },
  });
  assert.equal(splitRes.reason, 'SPLIT');
  assert.ok(splitRes.variant === 'on' || splitRes.variant === 'off');
});

test('evaluator never throws and returns structured ERROR codes for missing flags, bad context, and type mismatch', () => {
  // Oracle: fail-safe evaluation contract (never throw).
  const store = createFlagStore(sampleFlagSet());

  const missing = evaluateFlag(store, 'does-not-exist', {});
  assert.equal(missing.reason, 'ERROR');
  if (missing.reason === 'ERROR') assert.equal(missing.errorCode, 'FLAG_NOT_FOUND');

  const badKey = evaluateFlag(store, '../evil', {});
  assert.equal(badKey.reason, 'ERROR');
  if (badKey.reason === 'ERROR') assert.equal(badKey.errorCode, 'PARSE_ERROR');

  const badCtx = evaluateFlag(store, 'welcome-banner', 'not-an-object' as unknown as Record<string, never>);
  assert.equal(badCtx.reason, 'ERROR');
  if (badCtx.reason === 'ERROR') assert.equal(badCtx.errorCode, 'INVALID_CONTEXT');

  const pollutedCtx = JSON.parse('{"targetingKey":"u1","attributes":{"__proto__":{"admin":true}}}');
  const pollutedRes = evaluateFlag(store, 'new-checkout', pollutedCtx);
  assert.equal(pollutedRes.reason, 'ERROR');
  if (pollutedRes.reason === 'ERROR') assert.equal(pollutedRes.errorCode, 'INVALID_CONTEXT');

  const mismatch = evaluateFlag(store, 'welcome-banner', {}, { expectedType: 'boolean' });
  assert.equal(mismatch.reason, 'ERROR');
  if (mismatch.reason === 'ERROR') assert.equal(mismatch.errorCode, 'TYPE_MISMATCH');
});

test('object flag values returned by evaluator are cloned and cannot mutate the store', () => {
  // Oracle: store immutability invariant.
  const store = createFlagStore(sampleFlagSet());
  const first = evaluateFlag<Record<string, unknown>>(store, 'ui-theme', {});
  assert.equal(first.reason, 'STATIC');
  if (first.reason !== 'ERROR') {
    first.value.bg = '#ff0000';
  }
  const second = evaluateFlag<Record<string, unknown>>(store, 'ui-theme', {});
  assert.equal(second.reason, 'STATIC');
  if (second.reason !== 'ERROR') {
    assert.equal(second.value.bg, '#ffffff');
  }
});

test('evaluateBulk returns flags in deterministic sorted key order', () => {
  // Oracle: sorted keys invariant across evaluations.
  const store = createFlagStore(sampleFlagSet());
  const bulk = evaluateBulk(store, { targetingKey: 'u1', attributes: { region: 'us-east' } });
  const keys = bulk.flags.map((f) => f.key);
  assert.deepEqual(keys, [...keys].sort());
  assert.equal(keys.length, 5);
  assert.deepEqual(bulk.metadata, { environment: 'staging', revision: 42 });
});

// ---------------------------------------------------------------------------
// OFREP v1 HTTP handler
// ---------------------------------------------------------------------------

test('OFREP v1 single flag endpoint evaluates flat and nested context and returns 200', async () => {
  // Oracle: OFREP v1 POST /ofrep/v1/evaluate/flags/{key}.
  const store = createFlagStore(sampleFlagSet());

  const flatReq = new Request('https://flags.example/ofrep/v1/evaluate/flags/rate-limit', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ context: { targetingKey: 'u1', plan: 'pro-enterprise', active: true } }),
  });
  const flatRes = await handleOfrepRequest(flatReq, store);
  assert.equal(flatRes.status, 200);
  const flatJson = await flatRes.json();
  assert.equal(flatJson.key, 'rate-limit');
  assert.equal(flatJson.value, 240);
  assert.equal(flatJson.variant, 'elevated');
  assert.equal(flatJson.reason, 'TARGETING_MATCH');

  const nestedReq = new Request('https://flags.example/ofrep/v1/evaluate/flags/new-checkout', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ context: { targetingKey: 'u1', attributes: { tenant: 'alpha' } } }),
  });
  const nestedRes = await handleOfrepRequest(nestedReq, store);
  assert.equal(nestedRes.status, 200);
  const nestedJson = await nestedRes.json();
  assert.equal(nestedJson.value, true);
  assert.equal(nestedJson.reason, 'TARGETING_MATCH');
});

test('OFREP v1 single endpoint returns 404 for FLAG_NOT_FOUND and 400 for malformed keys/JSON/context', async () => {
  // Oracle: OFREP v1 HTTP status mapping.
  const store = createFlagStore(sampleFlagSet());

  const notFound = await handleOfrepRequest(
    new Request('https://flags.example/ofrep/v1/evaluate/flags/unknown-flag', {
      method: 'POST',
      body: '{}',
    }),
    store,
  );
  assert.equal(notFound.status, 404);
  assert.equal((await notFound.json()).errorCode, 'FLAG_NOT_FOUND');

  const badKeys = ['', '%ZZ', 'a%2Fb', 'a%5Cb', 'a/b', '%00', 'foo%2e%2ebar', 'foo%0Abar', '__proto__'];
  for (const rawKey of badKeys) {
    const res = await handleOfrepRequest(
      new Request(`https://flags.example/ofrep/v1/evaluate/flags/${rawKey}`, {
        method: 'POST',
        body: '{}',
      }),
      store,
    );
    assert.equal(res.status, 400, `expected 400 for raw key ${JSON.stringify(rawKey)}`);
    assert.equal((await res.json()).errorCode, 'PARSE_ERROR');
  }

  // Standalone %2e%2e is collapsed by WHATWG URL parsing before reaching the handler -> 404.
  const dotDotTraversal = await handleOfrepRequest(
    new Request('https://flags.example/ofrep/v1/evaluate/flags/%2e%2e', {
      method: 'POST',
      body: '{}',
    }),
    store,
  );
  assert.equal(dotDotTraversal.status, 404);

  const malformedJson = await handleOfrepRequest(
    new Request('https://flags.example/ofrep/v1/evaluate/flags/welcome-banner', {
      method: 'POST',
      body: '{bad-json',
    }),
    store,
  );
  assert.equal(malformedJson.status, 400);
  assert.equal((await malformedJson.json()).errorCode, 'PARSE_ERROR');

  const badContext = await handleOfrepRequest(
    new Request('https://flags.example/ofrep/v1/evaluate/flags/welcome-banner', {
      method: 'POST',
      body: JSON.stringify({ context: { targetingKey: 123 } }),
    }),
    store,
  );
  assert.equal(badContext.status, 400);
  assert.equal((await badContext.json()).errorCode, 'INVALID_CONTEXT');

  const pollutedBody = await handleOfrepRequest(
    new Request('https://flags.example/ofrep/v1/evaluate/flags/welcome-banner', {
      method: 'POST',
      body: '{"context":{"__proto__":{"polluted":true}}}',
    }),
    store,
  );
  assert.equal(pollutedBody.status, 400);
  assert.equal((await pollutedBody.json()).errorCode, 'INVALID_CONTEXT');
});

test('OFREP v1 enforces 405 for non-POST methods and 413 for oversized bodies', async () => {
  // Oracle: HTTP method allowlist (POST only) and body size limit (both header and streamed).
  const store = createFlagStore(sampleFlagSet());

  const wrongMethod = await handleOfrepRequest(
    new Request('https://flags.example/ofrep/v1/evaluate/flags/welcome-banner', {
      method: 'GET',
    }),
    store,
  );
  assert.equal(wrongMethod.status, 405);
  assert.equal(wrongMethod.headers.get('allow'), 'POST');

  const bigBody = JSON.stringify({ context: { targetingKey: 'x'.repeat(200) } });
  const oversized = await handleOfrepRequest(
    new Request('https://flags.example/ofrep/v1/evaluate/flags/welcome-banner', {
      method: 'POST',
      body: bigBody,
    }),
    store,
    { maxBodyBytes: 64 },
  );
  assert.equal(oversized.status, 413);
  assert.equal((await oversized.json()).errorCode, 'PARSE_ERROR');

  // Streamed body without Content-Length header must also hit 413.
  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      const encoder = new TextEncoder();
      controller.enqueue(encoder.encode('{"context":{"pad":"'));
      controller.enqueue(encoder.encode('a'.repeat(120)));
      controller.enqueue(encoder.encode('"}}'));
      controller.close();
    },
  });
  const streamedOversized = await handleOfrepRequest(
    new Request('https://flags.example/ofrep/v1/evaluate/flags', {
      method: 'POST',
      body: stream,
      duplex: 'half',
    } as RequestInit),
    store,
    { maxBodyBytes: 64 },
  );
  assert.equal(streamedOversized.status, 413);
});

test('OFREP v1 bulk endpoint supports ETag and If-None-Match 304 (strong and weak)', async () => {
  // Oracle: RFC 9110 §8.8.3.2 weak comparison for If-None-Match -> 304 Not Modified.
  const store = createFlagStore(sampleFlagSet());

  const firstRes = await handleOfrepRequest(
    new Request('https://flags.example/ofrep/v1/evaluate/flags', {
      method: 'POST',
      body: JSON.stringify({ context: { targetingKey: 'u1' } }),
    }),
    store,
  );
  assert.equal(firstRes.status, 200);
  const etag = firstRes.headers.get('etag');
  assert.ok(etag && etag.startsWith('"') && etag.endsWith('"'));
  const body = await firstRes.json();
  assert.equal(body.flags.length, 5);

  const exact304 = await handleOfrepRequest(
    new Request('https://flags.example/ofrep/v1/evaluate/flags', {
      method: 'POST',
      headers: { 'if-none-match': etag },
      body: '{}',
    }),
    store,
  );
  assert.equal(exact304.status, 304);
  assert.equal(exact304.headers.get('etag'), etag);
  assert.equal(await exact304.text(), '');

  const weak304 = await handleOfrepRequest(
    new Request('https://flags.example/ofrep/v1/evaluate/flags', {
      method: 'POST',
      headers: { 'if-none-match': `"stale", W/${etag}` },
      body: '{}',
    }),
    store,
  );
  assert.equal(weak304.status, 304);

  const miss200 = await handleOfrepRequest(
    new Request('https://flags.example/ofrep/v1/evaluate/flags', {
      method: 'POST',
      headers: { 'if-none-match': '"other-etag"' },
      body: '{}',
    }),
    store,
  );
  assert.equal(miss200.status, 200);
});

// ---------------------------------------------------------------------------
// OpenTelemetry evaluation event formatter & zero-PII guarantee
// ---------------------------------------------------------------------------

test('OTel event formatter emits semantic-convention fields with zero PII leakage and hashes context.id by default', async () => {
  // Oracle: OpenTelemetry feature_flag.evaluation semantic conventions allowlist + default SHA-256 context ID hashing.
  const store = createFlagStore(sampleFlagSet());
  const emitted: OtelFeatureFlagEvaluationEvent[] = [];

  const res = await handleOfrepRequest(
    new Request('https://flags.example/ofrep/v1/evaluate/flags/new-checkout', {
      method: 'POST',
      body: JSON.stringify({
        context: {
          targetingKey: 'user-99',
          email: 'secret-alice@developing.today',
          ssn: '123-45-6789',
          ip: '198.51.100.7',
          token: 'bearer-top-secret',
        },
      }),
    }),
    store,
    {
      providerName: 'cf-workers-ofrep',
      onEvaluate: (ev) => emitted.push(ev),
    },
  );
  assert.equal(res.status, 200);
  assert.equal(emitted.length, 1);

  const event = emitted[0];
  assert.equal(event.name, 'feature_flag.evaluation');
  assert.deepEqual(Object.keys(event.attributes).sort(), [
    'feature_flag.context.id',
    'feature_flag.key',
    'feature_flag.provider.name',
    'feature_flag.result.reason',
    'feature_flag.variant',
  ]);
  assert.equal(event.attributes['feature_flag.key'], 'new-checkout');
  assert.equal(event.attributes['feature_flag.provider.name'], 'cf-workers-ofrep');
  assert.equal(event.attributes['feature_flag.variant'], 'on');
  assert.equal(event.attributes['feature_flag.result.reason'], 'targeting_match');
  const expectedHash = `sha256:${createHash('sha256').update('user-99', 'utf8').digest('hex')}`;
  assert.equal(event.attributes['feature_flag.context.id'], expectedHash);

  const serialized = JSON.stringify(event);
  for (const secret of ['user-99', 'secret-alice@developing.today', '123-45-6789', '198.51.100.7', 'bearer-top-secret']) {
    assert.ok(!serialized.includes(secret), `PII/secret leaked into OTel event: ${secret}`);
  }

  // Explicit opt-out emits raw context.id (still allowlisted, still no other PII).
  const optedOut = formatEvaluationEvent(
    evaluateFlag(store, 'welcome-banner', { targetingKey: 'user-99' }),
    { contextId: 'user-99', hashContextId: false },
  );
  assert.equal(optedOut.attributes['feature_flag.context.id'], 'user-99');
});

test('OTel event formatter handles error results, full SHA-256 context ID hashing, and strips control chars on direct calls', () => {
  // Oracle: error events emit feature_flag.error.type without variant; hashContextId defaults true with full 64-hex SHA-256.
  const store = createFlagStore(sampleFlagSet());
  const errRes = evaluateFlag(store, 'missing-flag', {});
  const errEvent = formatEvaluationEvent(errRes, {
    contextId: 'alice@example.com',
    timestamp: '2026-12-21T00:00:00.000Z',
  });

  assert.equal(errEvent.name, 'feature_flag.evaluation');
  assert.equal(errEvent.timestamp, '2026-12-21T00:00:00.000Z');
  assert.equal(errEvent.attributes['feature_flag.provider.name'], DEFAULT_PROVIDER_NAME);
  assert.equal(errEvent.attributes['feature_flag.result.reason'], 'error');
  assert.equal(errEvent.attributes['feature_flag.error.type'], 'flag_not_found');
  assert.equal(errEvent.attributes['feature_flag.variant'], undefined);
  assert.ok(!JSON.stringify(errEvent).includes('alice@example.com'));
  const expectedAliceHash = `sha256:${createHash('sha256').update('alice@example.com', 'utf8').digest('hex')}`;
  assert.equal(errEvent.attributes['feature_flag.context.id'], expectedAliceHash);
  assert.match(errEvent.attributes['feature_flag.context.id'] ?? '', /^sha256:[0-9a-f]{64}$/);

  // Direct evaluateFlag bypassing HTTP validation must still have control chars stripped in OTel output.
  const badDirectRes = evaluateFlag(store, 'bad\r\n\u0085\u009bkey', {});
  const sanitizedErr = formatEvaluationEvent(badDirectRes);
  assert.equal(sanitizedErr.attributes['feature_flag.key'], 'badkey');
  assert.equal(/[\u0000-\u001F\u007F-\u009F]/.test(sanitizedErr.attributes['feature_flag.key']), false);

  const sanitizedVariant = formatEvaluationEvent({
    key: 'v\r\nflag',
    value: 'ok',
    reason: 'STATIC',
    variant: 'var\u0085\u009biant',
  });
  assert.equal(sanitizedVariant.attributes['feature_flag.key'], 'vflag');
  assert.equal(sanitizedVariant.attributes['feature_flag.variant'], 'variant');

  const bulk = formatBulkEvaluationEvents(evaluateBulk(store, {}).flags);
  assert.equal(bulk.length, 5);
});

// ---------------------------------------------------------------------------
// Iteration 2 security & hardening regressions
// ---------------------------------------------------------------------------

test('OFREP v1 rejects deeply nested JSON arrays and objects cleanly with HTTP 400 (no stack overflow)', async () => {
  // Oracle: JSON nesting deeper than MAX_JSON_DEPTH (32) returns HTTP 400 without throwing RangeError.
  const store = createFlagStore(sampleFlagSet());
  const payloads = [
    { label: 'arr-6500', body: `{"context":{"a":${'['.repeat(6500)}${']'.repeat(6500)}}}` },
    { label: 'obj-6500', body: `{"context":{"a":${'{"k":'.repeat(6500)}1${'}'.repeat(6500)}}}` },
    { label: 'unknown-top-6500', body: `{"u":${'{"k":'.repeat(6500)}1${'}'.repeat(6500)}}` },
    { label: `depth-${MAX_JSON_DEPTH + 1}`, body: `{"a":${'['.repeat(MAX_JSON_DEPTH + 1)}${']'.repeat(MAX_JSON_DEPTH + 1)}}` },
  ];

  for (const endpoint of [
    'https://flags.example/ofrep/v1/evaluate/flags',
    'https://flags.example/ofrep/v1/evaluate/flags/welcome-banner',
  ]) {
    // Exact boundary depth === MAX_JSON_DEPTH is accepted (root=0, arrays 1..MAX_JSON_DEPTH).
    const boundaryRes = await handleOfrepRequest(
      new Request(endpoint, {
        method: 'POST',
        body: `{"a":${'['.repeat(MAX_JSON_DEPTH)}${']'.repeat(MAX_JSON_DEPTH)}}`,
      }),
      store,
    );
    assert.equal(boundaryRes.status, 200, `${endpoint} exact MAX_JSON_DEPTH should return 200`);

    for (const payload of payloads) {
      assert.ok(Buffer.byteLength(payload.body, 'utf8') < 64 * 1024, `${payload.label} must fit under 64 KiB`);
      const res = await handleOfrepRequest(
        new Request(endpoint, { method: 'POST', body: payload.body }),
        store,
      );
      assert.equal(res.status, 400, `${endpoint} ${payload.label} must return 400`);
      const json = await res.json();
      assert.equal(json.reason, 'ERROR');
      assert.equal(json.errorCode, 'PARSE_ERROR');
    }
  }
});

test('validateFlagSet rejects C1 control characters (\\u0080-\\u009F) across string variants, metadata, and attributes', () => {
  // Oracle: C1 control chars including NEL (\u0085) and CSI (\u009B) are rejected identically to C0/DEL.
  const c1Chars = ['\u0080', '\u0085', '\u009b', '\u009f'];
  for (const ch of c1Chars) {
    const varRes = validateFlagSet({
      schemaVersion: '1.0',
      flags: {
        f: { type: 'string', state: 'ENABLED', variants: { a: `bad${ch}val` }, defaultVariant: 'a' },
      },
    });
    assert.equal(varRes.ok, false, `variant with U+${ch.charCodeAt(0).toString(16)} must fail`);

    const metaRes = validateFlagSet({
      schemaVersion: '1.0',
      metadata: { note: `bad${ch}meta` },
      flags: {
        f: { type: 'boolean', state: 'ENABLED', variants: { a: true }, defaultVariant: 'a' },
      },
    });
    assert.equal(metaRes.ok, false, `metadata with U+${ch.charCodeAt(0).toString(16)} must fail`);

    const ctxRes = evaluateFlag(createFlagStore(sampleFlagSet()), 'welcome-banner', {
      targetingKey: `user${ch}1`,
    });
    assert.equal(ctxRes.reason, 'ERROR');
    if (ctxRes.reason === 'ERROR') {
      assert.equal(ctxRes.errorCode, 'INVALID_CONTEXT');
    }
  }
});

test('validateFlagSet enforces MAX_IN_VALUES (1024) cap on "in" targeting arrays', () => {
  // Oracle: "in" arrays of length <= MAX_IN_VALUES pass; MAX_IN_VALUES + 1 and 100,000 fail.
  const makeFlagSet = (count: number): FlagSet => ({
    schemaVersion: '1.0',
    flags: {
      f: {
        type: 'boolean',
        state: 'ENABLED',
        variants: { on: true, off: false },
        defaultVariant: 'off',
        targeting: [
          {
            conditions: [
              { attribute: 'tenant', op: 'in', value: Array.from({ length: count }, (_, i) => `t-${i}`) },
            ],
            variant: 'on',
          },
        ],
      },
    },
  });

  assert.equal(validateFlagSet(makeFlagSet(MAX_IN_VALUES)).ok, true);
  assert.equal(validateFlagSet(makeFlagSet(MAX_IN_VALUES + 1)).ok, false);
  assert.equal(validateFlagSet(makeFlagSet(100_000)).ok, false);
});

test('matchesIfNoneMatch enforces RFC 9110 case-sensitive W/ prefix and standalone "*"', async () => {
  // Oracle: RFC 9110 §8.8.3 (case-sensitive W/, no OWS after W/) and §13.1.2 (standalone *).
  const store = createFlagStore(sampleFlagSet());
  const etag = store.etag;

  const cases: Array<{ header: string; expectedStatus: number; label: string }> = [
    { header: '*', expectedStatus: 304, label: 'standalone wildcard' },
    { header: `W/${etag}`, expectedStatus: 304, label: 'uppercase W/ weak match' },
    { header: `w/${etag}`, expectedStatus: 200, label: 'lowercase w/ rejected' },
    { header: `W/ ${etag}`, expectedStatus: 200, label: 'OWS after W/ rejected' },
    { header: '"deadbeef", *', expectedStatus: 200, label: 'wildcard in list rejected' },
    { header: '*, "deadbeef"', expectedStatus: 200, label: 'leading wildcard in list rejected' },
  ];

  for (const tc of cases) {
    const res = await handleOfrepRequest(
      new Request('https://flags.example/ofrep/v1/evaluate/flags', {
        method: 'POST',
        headers: { 'if-none-match': tc.header },
        body: '{}',
      }),
      store,
    );
    assert.equal(res.status, tc.expectedStatus, `${tc.label}: ${tc.header}`);
  }
});

test('store.getFlag() returns a defensive copy so external mutations cannot corrupt store state', () => {
  // Oracle: mutating returned FlagDefinition (variants, targeting, metadata, state) leaves store unchanged.
  const store = createFlagStore(sampleFlagSet());
  const flag = store.getFlag('ui-theme');
  assert.ok(flag);
  (flag.variants.light as Record<string, unknown>).bg = '#pwned';
  flag.state = 'DISABLED';
  flag.targeting.push({ conditions: [], variant: 'dark' });

  const fresh = store.getFlag('ui-theme');
  assert.ok(fresh);
  assert.equal((fresh.variants.light as Record<string, unknown>).bg, '#ffffff');
  assert.equal(fresh.state, 'ENABLED');
  assert.equal(fresh.targeting.length, 0);

  const checkout = store.getFlag('new-checkout');
  assert.ok(checkout && checkout.metadata);
  checkout.metadata.owner = 'evil';
  assert.equal(store.getFlag('new-checkout')?.metadata?.owner, 'fleet');

  const evaluated = evaluateFlag<Record<string, unknown>>(store, 'ui-theme', {});
  assert.equal(evaluated.reason, 'STATIC');
  if (evaluated.reason !== 'ERROR') {
    assert.equal(evaluated.value.bg, '#ffffff');
  }
});

test('bulk OFREP endpoint contains errors thrown during formatBulkEvaluationEvents and onEvaluate', async () => {
  // Oracle: observability errors must never break HTTP 200 bulk evaluation responses.
  const store = createFlagStore(sampleFlagSet());

  const throwingOptions = {
    onEvaluate: () => {
      throw new Error('sink failed');
    },
  };
  Object.defineProperty(throwingOptions, 'providerName', {
    enumerable: true,
    get() {
      throw new Error('providerName getter boom');
    },
  });

  const resFormatThrow = await handleOfrepRequest(
    new Request('https://flags.example/ofrep/v1/evaluate/flags', {
      method: 'POST',
      body: '{}',
    }),
    store,
    throwingOptions,
  );
  assert.equal(resFormatThrow.status, 200);
  assert.equal((await resFormatThrow.json()).flags.length, 5);

  let callCount = 0;
  const resCallbackThrow = await handleOfrepRequest(
    new Request('https://flags.example/ofrep/v1/evaluate/flags', {
      method: 'POST',
      body: '{}',
    }),
    store,
    {
      onEvaluate: () => {
        callCount += 1;
        throw new Error('onEvaluate boom');
      },
    },
  );
  assert.equal(resCallbackThrow.status, 200);
  assert.equal(callCount, 5);
});
