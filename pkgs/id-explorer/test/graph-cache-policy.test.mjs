import assert from "node:assert/strict";
import test from "node:test";
import { resolveCachePolicy, verifyCachePolicy } from "../graph/cache-policy.mjs";

const layer = settings => ({ label:"v1", settings });
const input = {
  app:layer({ startupPrefetch:true, appBytes:90, retainMs:40 }),
  host:layer({ startupPrefetch:false, appBytes:30, allowStale:true }),
  user:layer({ startupPrefetch:true, appBytes:50, pin:true }),
};

test("every retention choice records its source, even when lower preferences change", () => {
  const defaults = resolveCachePolicy();
  assert.deepEqual(defaults.settings,{ startupPrefetch:false, latePrefetch:false,
    pin:false, allowStale:false, retainMs:0, revalidateMs:0, appBytes:null, userBytes:null });
  const policy = resolveCachePolicy(input);
  assert.equal(policy.settings.startupPrefetch,true);
  assert.equal(policy.settings.appBytes,50);
  assert.equal(policy.provenance.appBytes.level,"user");
  assert.equal(policy.provenance.retainMs.level,"app");
  assert.equal(policy.provenance.allowStale.level,"host");
  assert.equal(policy.provenance.userBytes.level,"default");
  assert.equal(resolveCachePolicy({ ...input, user:layer({ pin:true, appBytes:50, startupPrefetch:true }) }).version,
    policy.version);
  const changed = resolveCachePolicy({ ...input, host:layer({ ...input.host.settings, appBytes:40 }) });
  assert.notEqual(policy.version,changed.version);
  assert.deepEqual(policy.settings,changed.settings);
  assert.deepEqual(verifyCachePolicy(structuredClone(policy),policy.version),policy);
  assert.throws(()=>verifyCachePolicy(policy,changed.version),{ code:"version" });
  assert.throws(()=>{ policy.settings.pin = false; },TypeError);
  const forged = structuredClone(policy);
  forged.provenance.pin.level = "host";
  assert.throws(()=>verifyCachePolicy(forged,policy.version),{ code:"version" });
});

test("only approved safety and classification ceilings can tighten a user's policy", () => {
  const ceilings = {
    appBytes:{ label:"class", reason:"classification", value:20 },
    pin:{ label:"safety", reason:"safety", value:false },
    retainMs:{ label:"class", reason:"classification", value:5000 },
  };
  const request = { ...input, ceilings };
  assert.throws(()=>resolveCachePolicy(request),{ code:"ceiling" });
  const authority = { allowCeiling:decision=>decision.level==="host" };
  const policy = resolveCachePolicy(request,authority);
  assert.equal(policy.settings.appBytes,20);
  assert.equal(policy.provenance.appBytes.reason,"classification");
  assert.equal(policy.settings.pin,false);
  assert.equal(policy.settings.retainMs,40);
  assert.equal(policy.provenance.retainMs.level,"app");
  assert.throws(()=>verifyCachePolicy(policy,policy.version),{ code:"ceiling" });
  assert.deepEqual(verifyCachePolicy(policy,policy.version,authority),policy);
  ceilings.pin.reason = "preference";
  assert.throws(()=>resolveCachePolicy(request,authority),{ code:"ceiling" });
});

test("refuse malformed preferences and hidden keys without invoking code", () => {
  let called = false;
  const getter = Object.defineProperty({}, "pin", { enumerable:true, get() { called = true; return true; } });
  for (const settings of [getter, { pin:1 }, { pin:undefined }, { pin:null }, { startupPrefetch:[] },
    { retainMs:1.5 }, { userBytes:Infinity }, { appBytes:-1 }, { revalidateMs:-0 },
    { appBytes:null }, { class:"public" }, { pin:true, [Symbol()]:false }, { allowStale:"yes" }])
    assert.throws(()=>resolveCachePolicy({ user:layer(settings) }),{ code:"cache-policy" });
  assert.equal(called,false);
});
