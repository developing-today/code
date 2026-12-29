import test from "node:test";
import assert from "node:assert/strict";

import {
  SAVE_SCHEMA,
  PERSONAL_BEST_SCHEMA,
  buildSaveKey,
  createSaveEnvelope,
  createMemorySaveStore,
  buildPersonalBestKey,
  createPersonalBestEnvelope,
  validatePersonalBestEnvelope,
  upsertPersonalBestRecord,
  createMemoryPersonalBestStore,
} from "../save-envelope.mjs";

const SHA_A = "a".repeat(64);
const SHA_B = "b".repeat(64);

test("Option 4 key isolation: id:pb:v1 keys are strictly distinct from id:save:v1 keys (oracle: Option 4 contract)", () => {
  const saveKey = buildSaveKey("wasm4", "wasm4-v1", SHA_A);
  const pbKeyPos = buildPersonalBestKey("wasm4", "wasm4-v1", SHA_A);
  const pbKeyObj = buildPersonalBestKey({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartDigestSha256: SHA_A,
  });
  const pbKeyObjAlias = buildPersonalBestKey({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    sha256: SHA_A,
  });

  assert.equal(PERSONAL_BEST_SCHEMA, "id.vm-pb/v1");
  assert.equal(SAVE_SCHEMA, "id.vm-save/v1");
  assert.equal(pbKeyPos, `id:pb:v1:wasm4:wasm4-v1:${SHA_A}`);
  assert.equal(pbKeyObj, pbKeyPos);
  assert.equal(pbKeyObjAlias, pbKeyPos);
  assert.notEqual(pbKeyPos, saveKey);

  assert.throws(() => buildPersonalBestKey("BAD_SYS", "wasm4-v1", SHA_A));
  assert.throws(() => buildPersonalBestKey("wasm4", "wasm4-v1", "not-hex"));
  assert.throws(() => buildPersonalBestKey(["wasm4", "wasm4-v1", SHA_A]));
});

test("Option 4 envelope creation, validation, trust enforcement, and TOCTOU/prototype safety (oracle: save-envelope.mjs)", () => {
  const env = createPersonalBestEnvelope({
    systemId: "zzt",
    profileId: "zzt-v32",
    cartId: "zzt/beacon_hall",
    sha256: SHA_A,
    updatedAt: 1000,
    records: [
      {
        boardId: "main",
        metric: "points",
        sort: "desc",
        value: 35,
        metrics: { gems: 3, health: 100 },
        recordedAt: 1000,
      },
    ],
  });
  assert.equal(Object.isFrozen(env), true);
  assert.equal(env.schema, PERSONAL_BEST_SCHEMA);
  assert.equal(env.records[0].trust, "self_reported");

  // Valid envelope passes strict identity checks
  const ok = validatePersonalBestEnvelope(env, {
    systemId: "zzt",
    profileId: "zzt-v32",
    sha256: SHA_A,
    cartId: "zzt/beacon_hall",
  });
  assert.equal(ok.ok, true);

  // Identity mismatches fail closed
  assert.equal(
    validatePersonalBestEnvelope(env, { sha256: SHA_B }).code,
    "digest_mismatch",
  );
  assert.equal(
    validatePersonalBestEnvelope(env, { systemId: "nes" }).code,
    "system_mismatch",
  );

  // Forged trust level (e.g. verified_replay) MUST fail closed
  const forged = {
    schema: PERSONAL_BEST_SCHEMA,
    systemId: "zzt",
    profileId: "zzt-v32",
    cartId: "zzt/beacon_hall",
    sha256: SHA_A,
    updatedAt: 1000,
    records: [
      {
        boardId: "main",
        metric: "points",
        sort: "desc",
        value: 999999,
        trust: "verified_replay",
        recordedAt: 1000,
      },
    ],
  };
  const forgedRes = validatePersonalBestEnvelope(forged);
  assert.equal(forgedRes.ok, false);
  assert.equal(forgedRes.code, "invalid_trust");

  assert.throws(() =>
    createPersonalBestEnvelope({
      systemId: "zzt",
      profileId: "zzt-v32",
      cartId: "zzt/beacon_hall",
      sha256: SHA_A,
      records: [{ boardId: "main", metric: "points", value: 10, trust: "verified_replay" }],
    }),
  );

  // Prototype pollution key rejection
  const polluted = JSON.parse(
    `{"schema":"id.vm-pb/v1","systemId":"zzt","profileId":"zzt-v32","cartId":"zzt/a","sha256":"${SHA_A}","updatedAt":0,"records":[],"__proto__":{"pwned":1}}`,
  );
  const polRes = validatePersonalBestEnvelope(polluted);
  assert.equal(polRes.ok, false);

  // TOCTOU getter read once
  let reads = 0;
  const toctou = {
    schema: PERSONAL_BEST_SCHEMA,
    systemId: "zzt",
    profileId: "zzt-v32",
    cartId: "zzt/a",
    get sha256() {
      reads += 1;
      return reads === 1 ? SHA_A : SHA_B;
    },
    updatedAt: 0,
    records: [],
  };
  const tocRes = validatePersonalBestEnvelope(toctou, { sha256: SHA_A });
  assert.equal(tocRes.ok, true);
  assert.equal(reads, 1);
  assert.equal(tocRes.value.sha256, SHA_A);
});

test("Option 4 upsertPersonalBestRecord supports desc, asc speedruns, multi-level, tie-breakers, and combat KDA (oracle: pure PB comparator)", () => {
  let env = createPersonalBestEnvelope({
    systemId: "pico8",
    profileId: "pico8-v1",
    cartId: "pico8/racer",
    sha256: SHA_A,
  });

  // 1. High score (desc) with tie-breaker (lower moves wins ties)
  let r = upsertPersonalBestRecord(env, {
    boardId: "main",
    metric: "points",
    sort: "desc",
    value: 1000,
    tieBreakers: [{ key: "moves", value: 50, sort: "asc" }],
    recordedAt: 10,
  });
  assert.equal(r.ok, true);
  assert.equal(r.improved, true);
  env = r.envelope;

  // Lower score does NOT overwrite PB
  r = upsertPersonalBestRecord(env, {
    boardId: "main",
    metric: "points",
    sort: "desc",
    value: 900,
    tieBreakers: [{ key: "moves", value: 10, sort: "asc" }],
    recordedAt: 20,
  });
  assert.equal(r.ok, true);
  assert.equal(r.improved, false);
  assert.equal(r.envelope.records[0].value, 1000);

  // Same score with better tie-breaker DOES improve PB
  r = upsertPersonalBestRecord(env, {
    boardId: "main",
    metric: "points",
    sort: "desc",
    value: 1000,
    tieBreakers: [{ key: "moves", value: 35, sort: "asc" }],
    recordedAt: 30,
  });
  assert.equal(r.ok, true);
  assert.equal(r.improved, true);
  env = r.envelope;
  assert.equal(env.records[0].tieBreakers[0].value, 35);

  // 2. Time-trial (asc — lower is better) per levelId
  r = upsertPersonalBestRecord(env, {
    boardId: "time-trial",
    levelId: "track-1",
    metric: "timeMs",
    sort: "asc",
    value: 45200,
    metrics: { splitsMs: [15100, 15000, 15100], bestLapMs: 15000 },
    recordedAt: 40,
  });
  assert.equal(r.ok, true);
  assert.equal(r.improved, true);
  env = r.envelope;

  // Slower time does NOT overwrite
  r = upsertPersonalBestRecord(env, {
    boardId: "time-trial",
    levelId: "track-1",
    metric: "timeMs",
    sort: "asc",
    value: 46000,
    recordedAt: 50,
  });
  assert.equal(r.improved, false);

  // Faster time DOES overwrite
  r = upsertPersonalBestRecord(env, {
    boardId: "time-trial",
    levelId: "track-1",
    metric: "timeMs",
    sort: "asc",
    value: 42800,
    recordedAt: 60,
  });
  assert.equal(r.improved, true);
  env = r.envelope;

  // Independent levelId on same boardId
  r = upsertPersonalBestRecord(env, {
    boardId: "time-trial",
    levelId: "track-2",
    metric: "timeMs",
    sort: "asc",
    value: 51000,
    recordedAt: 70,
  });
  assert.equal(r.improved, true);
  env = r.envelope;

  // 3. Combat KDA auto-computation
  r = upsertPersonalBestRecord(env, {
    boardId: "arena",
    metric: "kda",
    sort: "desc",
    value: 4.5,
    combat: { wins: 3, losses: 1, draws: 0, kills: 12, deaths: 4, assists: 6 },
    recordedAt: 80,
  });
  assert.equal(r.ok, true);
  assert.equal(r.record.combat.kda, 4.5);
  env = r.envelope;

  // Sort direction mismatch fails closed
  const badSort = upsertPersonalBestRecord(env, {
    boardId: "time-trial",
    levelId: "track-1",
    metric: "timeMs",
    sort: "desc",
    value: 99999,
  });
  assert.equal(badSort.ok, false);
  assert.equal(badSort.code, "sort_direction_mismatch");
  assert.equal(env.records.length, 4);
});

test("Option 4 store independence: restoring older save-state in save store never touches PB store (oracle: save/PB decoupling)", () => {
  const saveStore = createMemorySaveStore();
  const pbStore = createMemoryPersonalBestStore();

  const oldSave = createSaveEnvelope({
    systemId: "nes",
    profileId: "nes-v1",
    cartId: "nes/homebrew",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { frameCount: 10 },
  });
  assert.equal(saveStore.put(oldSave).ok, true);

  let pbEnv = createPersonalBestEnvelope({
    systemId: "nes",
    profileId: "nes-v1",
    cartId: "nes/homebrew",
    sha256: SHA_A,
  });
  pbEnv = upsertPersonalBestRecord(pbEnv, {
    boardId: "main",
    metric: "presses",
    sort: "desc",
    value: 42,
    recordedAt: 500,
  }).envelope;
  assert.equal(pbStore.put(pbEnv).ok, true);

  // Overwrite / delete save-state in save store
  assert.equal(saveStore.delete("nes", "nes-v1", SHA_A), true);
  assert.equal(saveStore.has("nes", "nes-v1", SHA_A), false);

  // PB store remains completely intact!
  assert.equal(pbStore.has("nes", "nes-v1", SHA_A), true);
  const loadedPb = pbStore.get("nes", "nes-v1", SHA_A);
  assert.equal(loadedPb.records[0].value, 42);
  assert.equal(loadedPb.records[0].trust, "self_reported");
});

test("Option 4 hardening: buildPersonalBestKey plain/forbidden-key/alias checks, validatePersonalBestEnvelope cartDigestSha256, and upsert metric/tiebreaker mismatches (oracle: F6 security invariants)", () => {
  // 1. buildPersonalBestKey rejects non-plain objects, own dangerous keys, and disagreeing digest aliases
  const dateWithProps = new Date();
  dateWithProps.systemId = "chip8";
  dateWithProps.profileId = "superchip";
  dateWithProps.cartDigestSha256 = SHA_A;
  assert.throws(() => buildPersonalBestKey(dateWithProps), /plain object/i);

  const protoObj = JSON.parse(
    `{"systemId":"chip8","profileId":"superchip","cartDigestSha256":"${SHA_A}","__proto__":{"pwned":1}}`,
  );
  assert.throws(() => buildPersonalBestKey(protoObj), /forbidden key/i);

  const ctorObj = {
    systemId: "chip8",
    profileId: "superchip",
    cartDigestSha256: SHA_A,
    constructor: "bad",
  };
  assert.throws(() => buildPersonalBestKey(ctorObj), /forbidden key/i);

  const prototypeObj = {
    systemId: "chip8",
    profileId: "superchip",
    cartDigestSha256: SHA_A,
    prototype: {},
  };
  assert.throws(() => buildPersonalBestKey(prototypeObj), /forbidden key/i);

  assert.throws(
    () =>
      buildPersonalBestKey({
        systemId: "chip8",
        profileId: "superchip",
        cartDigestSha256: SHA_A,
        sha256: SHA_B,
      }),
    /disagree/i,
  );

  // 2. validatePersonalBestEnvelope honors expected.cartDigestSha256 and rejects conflicts
  const env = createPersonalBestEnvelope({
    systemId: "pico8",
    profileId: "pico8-v1",
    cartId: "pico8/racer",
    sha256: SHA_A,
    records: [
      {
        boardId: "main",
        metric: "points",
        sort: "desc",
        value: 1000,
        tieBreakers: [{ key: "bestLapMs", value: 15000, sort: "asc" }],
        recordedAt: 10,
      },
    ],
  });

  assert.equal(validatePersonalBestEnvelope(env, { cartDigestSha256: SHA_A }).ok, true);
  const wrongAlias = validatePersonalBestEnvelope(env, { cartDigestSha256: SHA_B });
  assert.equal(wrongAlias.ok, false);
  assert.equal(wrongAlias.code, "digest_mismatch");
  const conflictAlias = validatePersonalBestEnvelope(env, {
    sha256: SHA_A,
    cartDigestSha256: SHA_B,
  });
  assert.equal(conflictAlias.ok, false);
  assert.equal(conflictAlias.code, "digest_mismatch");

  // 3. upsertPersonalBestRecord fails closed on metric and tieBreaker mismatches
  const metricMismatch = upsertPersonalBestRecord(env, {
    boardId: "main",
    metric: "timeMs",
    sort: "desc",
    value: 2000,
    tieBreakers: [{ key: "bestLapMs", value: 14000, sort: "asc" }],
    recordedAt: 20,
  });
  assert.equal(metricMismatch.ok, false);
  assert.equal(metricMismatch.code, "metric_mismatch");

  const flippedTieSort = upsertPersonalBestRecord(env, {
    boardId: "main",
    metric: "points",
    sort: "desc",
    value: 1000,
    tieBreakers: [{ key: "bestLapMs", value: 99999, sort: "desc" }],
    recordedAt: 20,
  });
  assert.equal(flippedTieSort.ok, false);
  assert.equal(flippedTieSort.code, "tiebreaker_mismatch");

  const swappedTieKey = upsertPersonalBestRecord(env, {
    boardId: "main",
    metric: "points",
    sort: "desc",
    value: 1000,
    tieBreakers: [{ key: "deaths", value: 0, sort: "asc" }],
    recordedAt: 20,
  });
  assert.equal(swappedTieKey.ok, false);
  assert.equal(swappedTieKey.code, "tiebreaker_mismatch");

  const missingTie = upsertPersonalBestRecord(env, {
    boardId: "main",
    metric: "points",
    sort: "desc",
    value: 2000,
    recordedAt: 20,
  });
  assert.equal(missingTie.ok, false);
  assert.equal(missingTie.code, "tiebreaker_mismatch");

  const extraTie = upsertPersonalBestRecord(env, {
    boardId: "main",
    metric: "points",
    sort: "desc",
    value: 2000,
    tieBreakers: [
      { key: "bestLapMs", value: 14000, sort: "asc" },
      { key: "deaths", value: 0, sort: "asc" },
    ],
    recordedAt: 20,
  });
  assert.equal(extraTie.ok, false);
  assert.equal(extraTie.code, "tiebreaker_mismatch");
  assert.equal(env.records[0].value, 1000);
  assert.equal(env.records[0].tieBreakers[0].value, 15000);
});

test("Option 4 Iter3 hardening: buildPersonalBestKey requires Object.prototype and tieBreakers rejects extra keys & key/metric conflicts (oracle: F6 strict plain-object & tieBreaker hygiene)", () => {
  // 1. Reject Object.create(null), Object.create(Object.create(null)), and class extends null
  const nullProto = Object.assign(Object.create(null), {
    systemId: "nes",
    profileId: "nes-v1",
    cartDigestSha256: SHA_A,
  });
  assert.throws(() => buildPersonalBestKey(nullProto), /plain object/i);

  const nestedNullProto = Object.assign(Object.create(Object.create(null)), {
    systemId: "nes",
    profileId: "nes-v1",
    cartDigestSha256: SHA_A,
  });
  assert.throws(() => buildPersonalBestKey(nestedNullProto), /plain object/i);

  class NullSub extends null {
    constructor() {
      return Object.setPrototypeOf(
        { systemId: "nes", profileId: "nes-v1", cartDigestSha256: SHA_A },
        NullSub.prototype,
      );
    }
  }
  assert.throws(() => buildPersonalBestKey(new NullSub()), /plain object/i);
  assert.throws(() => buildPersonalBestKey(new Map()), /plain object/i);
  assert.throws(() => buildPersonalBestKey(/abc/), /plain object/i);

  // Plain object literal continues to succeed
  assert.equal(
    buildPersonalBestKey({ systemId: "nes", profileId: "nes-v1", cartDigestSha256: SHA_A }),
    `id:pb:v1:nes:nes-v1:${SHA_A}`,
  );

  // 2. tieBreakers rejects unknown extra keys and conflicting { key, metric }
  const baseEnv = createPersonalBestEnvelope({
    systemId: "pico8",
    profileId: "pico8-v1",
    cartId: "pico8/racer",
    sha256: SHA_A,
  });

  const extraKeyTb = upsertPersonalBestRecord(baseEnv, {
    boardId: "main",
    metric: "points",
    sort: "desc",
    value: 500,
    tieBreakers: [{ key: "bestLapMs", value: 12000, sort: "asc", evilExtra: 1 }],
    recordedAt: 10,
  });
  assert.equal(extraKeyTb.ok, false);
  assert.equal(extraKeyTb.code, "invalid_tiebreakers");

  const conflictKeyMetricTb = upsertPersonalBestRecord(baseEnv, {
    boardId: "main",
    metric: "points",
    sort: "desc",
    value: 500,
    tieBreakers: [{ key: "bestLapMs", metric: "deaths", value: 12000, sort: "asc" }],
    recordedAt: 10,
  });
  assert.equal(conflictKeyMetricTb.ok, false);
  assert.equal(conflictKeyMetricTb.code, "invalid_tiebreakers");

  // Matching { key, metric } succeeds cleanly
  const matchingKeyMetricTb = upsertPersonalBestRecord(baseEnv, {
    boardId: "main",
    metric: "points",
    sort: "desc",
    value: 500,
    tieBreakers: [{ key: "bestLapMs", metric: "bestLapMs", value: 12000, sort: "asc" }],
    recordedAt: 10,
  });
  assert.equal(matchingKeyMetricTb.ok, true);
  assert.equal(matchingKeyMetricTb.record.tieBreakers[0].key, "bestLapMs");
});


