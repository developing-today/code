import assert from "node:assert/strict";
import test from "node:test";
import { blake3Hex } from "../graph/blake3.mjs";
import { resolveTransferPolicy as resolve, verifyTransferPolicy as verify } from "../graph/transfer-policy.mjs";

const start = { cover: 0.8, waste: 0.35, diff: 0.7, smallBatch: 8 };
const measured = { flatBytes: 4096, assemblyFloorBytes: 7000, loadVeto: 0.75 };
const evidence = blake3Hex(new TextEncoder().encode("fixture-only measurement"));
const level = (settings, label = "pref") => ({ label, settings });
const bound = (value, reason = "safety") => ({ label: "host-cap", value, reason });
const authority = {
  acceptEvidence: entry => entry.evidence === evidence,
  allowCeiling: entry => entry.level === "host" && entry.label === "host-cap",
};
const versionOf = body => blake3Hex(new TextEncoder().encode(JSON.stringify(body)));

function frozen(value) {
  if (value === null || typeof value !== "object") return;
  assert.ok(Object.isFrozen(value));
  for (const child of Object.values(value)) frozen(child);
}

test("oracle: four accepted starting values and three deliberately absent thresholds", () => {
  const policy = resolve();
  assert.deepEqual(policy.settings, { ...start, flatBytes: null, assemblyFloorBytes: null, loadVeto: null });
  for (const name of Object.keys(start)) {
    assert.equal(policy.provenance[name].level, "default");
    assert.equal(policy.provenance[name].reason, "accepted");
  }
  for (const name of Object.keys(measured))
    assert.deepEqual(policy.provenance[name], { level: "unset", label: null, reason: "metering-required" });
  assert.match(policy.version, /^[a-f0-9]{64}$/);
  const { version, ...body } = policy;
  assert.equal(versionOf(body), version);
  assert.deepEqual(verify(JSON.parse(JSON.stringify(policy)), version), policy);
  frozen(policy);
});

test("oracle: first defined user, host or app preference wins independently for every supplied subset", () => {
  // All combinations of four-bit masks at all three levels.
  const names = Object.keys(start);
  const values = { app: [0.1, 0.2, 0.3, 1], host: [0.4, 0.5, 0.6, 2], user: [0.9, 0.8, 0.7, 0] };
  for (let bits = 0; bits < 4096; ++bits) {
    const input = {};
    for (const [levelIndex, owner] of Object.keys(values).entries()) {
      const mask = (bits >> (4 * levelIndex)) & 15;
      if (!mask) continue;
      const settings = {};
      names.forEach((key, i) => { if (mask & (1 << i)) settings[key] = values[owner][i]; });
      input[owner] = level(settings, owner);
    }
    const policy = resolve(input);
    for (const name of names) {
      const winner = ["user", "host", "app"].find(owner => input[owner]?.settings[name] !== undefined);
      assert.equal(policy.settings[name], winner ? input[winner].settings[name] : start[name]);
      assert.equal(policy.provenance[name].level, winner ?? "default");
    }
  }
});

test("oracle: only authorized safety or classification bounds may tighten, never relax, any threshold", () => {
  const prior = { ...start, ...measured };
  const tighter = { cover: 0.9, waste: 0.2, diff: 0.5, smallBatch: 4,
    flatBytes: 500, assemblyFloorBytes: 8000, loadVeto: 0.65 };
  for (const reason of ["safety", "classification"]) {
    for (const [initial, limits] of [[prior, tighter], [tighter, prior]]) {
      const ceilings = Object.fromEntries(Object.entries(limits).map(([key, value]) =>
        [key, { ...bound(value, reason), evidence }]));
      const policy = resolve({ user: { ...level(initial), evidence }, ceilings }, authority);
      assert.deepEqual(policy.settings, tighter);
      for (const source of Object.values(policy.provenance)) {
        assert.equal(source.level, initial === prior ? "host" : "user");
        assert.equal(source.reason, initial === prior ? reason : "preference");
      }
      assert.deepEqual(verify(policy, policy.version, authority), policy);
    }
  }
});

test("oracle: an ordinary host preference or a purported exception cannot displace a user choice", () => {
  const user = level({ diff: 0.5 });
  assert.equal(resolve({ user, host: level({ diff: 0.4 }) }).settings.diff, 0.5);
  const input = { user, ceilings: { diff: bound(0.4) } };
  for (const reason of ["ordinary", "budget", "preference", "admin", "Safety"])
    assert.throws(() => resolve({ user, ceilings: { diff: bound(0.4, reason) } }, authority), { code: "ceiling" });
  for (const allowCeiling of [undefined, () => false, () => "true", async () => true,
    () => { throw Error("authority unavailable"); }])
    assert.throws(() => resolve(input, { allowCeiling }), { code: "ceiling" });
  assert.throws(() => resolve({ user, app: { ...level(start), ceilings: input.ceilings } }, authority));
  assert.throws(() => resolve({ user, host: { ...level(start), override: "safety" } }, authority));
  assert.throws(() => resolve({ user, ceilings: { diff: { ...bound(0.2), label: "app" } } }, authority));
  const accepted = resolve(input, authority);
  assert.throws(() => verify(accepted, accepted.version, { allowCeiling: () => false }), { code: "ceiling" });
});

test("oracle: unset knobs need live evidence acceptance at every level, even for a zero or ceiling", () => {
  for (const knob of Object.keys(measured)) {
    for (const owner of ["app", "host", "user", "ceilings"]) {
      const row = owner === "ceilings" ? bound(0) : level({ [knob]: 0 });
      const input = { [owner]: owner === "ceilings" ? { [knob]: row } : row };
      for (const invalid of [null, true, "measured", "A".repeat(64)]) {
        row.evidence = invalid;
        assert.throws(() => resolve(input, authority), { code: "evidence" });
      }
      delete row.evidence;
      assert.throws(() => resolve(input, authority), { code: "evidence" });
      row.evidence = evidence;
      assert.throws(() => resolve(input), { code: "evidence" });
      const seen = [];
      const policy = resolve(input, { ...authority, acceptEvidence(entry) {
        seen.push(entry);
        return authority.acceptEvidence(entry);
      } });
      assert.equal(seen.length, 1);
      assert.equal(seen[0].knob, knob);
      assert.equal(seen[0].value, 0);
      assert.equal(seen[0].level, owner === "ceilings" ? "host" : owner);
      frozen(seen[0]);
      assert.equal(policy.settings[knob], 0);
      assert.equal(policy.provenance[knob].evidence, evidence);
      assert.throws(() => verify(policy, policy.version, { ...authority, acceptEvidence: () => false }),
        { code: "evidence" });
    }
  }
});

test("oracle: version binds all labels, shadowed preferences, evidence, effective values and reasons in fixed order", () => {
  const input = { host: level({ diff: 0.6, waste: 0.2 }), user: level({ diff: 0.4 }),
    ceilings: { cover: bound(0.9) } };
  const original = resolve(input, authority);
  const reordered = resolve({ ceilings: { cover: { reason: "safety", value: 0.9, label: "host-cap" } },
    user: input.user, host: { settings: { waste: 0.2, diff: 0.6 }, label: "pref" } }, authority);
  assert.deepEqual(reordered, original);
  const versions = new Set([original.version]);
  for (const edit of [
    row => { row.host.label = "changed"; }, row => { row.user.label = "changed"; },
    row => { row.host.settings.diff = 0.65; }, row => { row.user.settings.diff = 0.6; },
    row => { delete row.user; }, row => { row.ceilings.cover.reason = "classification"; },
    row => { row.host.evidence = evidence; },
  ]) {
    const changed = structuredClone(input);
    edit(changed);
    const next = resolve(changed, authority);
    assert.ok(!versions.has(next.version));
    versions.add(next.version);
    assert.throws(() => verify(next, original.version, authority), { code: "version" });
  }
});

test("oracle: immutable snapshots and full re-derivation reject edited or partially forged evidence", () => {
  const input = { host: level({ waste: 0.2 }), user: level({ cover: 0.9 }),
    ceilings: { waste: bound(0.1) } };
  const policy = resolve(input, authority), pin = policy.version;
  input.user.settings.cover = 0;
  input.ceilings.waste.value = 1;
  assert.equal(policy.settings.cover, 0.9);
  assert.equal(policy.ceilings.waste.value, 0.1);
  assert.throws(() => { policy.provenance.cover.label = "new"; }, TypeError);
  assert.throws(() => { policy.settings.diff = 0; }, TypeError);
  assert.throws(() => verify(policy));
  frozen(verify(structuredClone(policy), pin, authority));
  for (const edit of [
    row => { row.schema = "v2"; }, row => { row.version = "0".repeat(64); },
    row => { row.levels.user.label = "new"; }, row => { row.levels.host.settings.waste = 0.3; },
    row => { row.ceilings.waste.reason = "classification"; }, row => { row.provenance.waste.level = "user"; },
    row => { delete row.provenance.diff; }, row => { row.settings.cover = 0; },
    row => { row.settings.allowPrivate = true; }, row => { row.extra = "unknown"; },
  ]) {
    const forged = structuredClone(policy);
    edit(forged);
    assert.throws(() => verify(forged, pin, authority));
  }
  const { version, ...forged } = structuredClone(policy);
  forged.settings.cover = 0;
  const replaced = versionOf(forged);
  assert.notEqual(replaced, version);
  assert.throws(() => verify({ ...forged, version: replaced }, replaced, authority), { code: "version" });
});

test("oracle: only finite domain values and plain declared data can enter policy records", () => {
  for (const key of Object.keys({ ...start, ...measured })) {
    const fraction = ["cover", "waste", "diff", "loadVeto"].includes(key);
    for (const value of [-1, -0, NaN, Infinity, "0", null, true, undefined,
      ...(fraction ? [1.01] : [1.5, Number.MAX_SAFE_INTEGER + 1])]) {
      assert.throws(() => resolve({ app: { ...level({ [key]: value }), evidence } }, authority));
    }
  }
  for (const unknown of ["authority", "classification", "clearance", "capability", "allow", "budget", "cache"])
    assert.throws(() => resolve({ user: level({ [unknown]: true }) }));
  let calls = 0;
  const getter = { get cover() { ++calls; return 1; } };
  const hidden = Object.defineProperty({ cover: 1 }, "extra", { value: 1 });
  for (const settings of [getter, hidden, { [Symbol()]: 1 }, Object.create({ cover: 1 }),
    JSON.parse('{"__proto__":{"diff":1}}'), { toJSON() { ++calls; } }, [], {}])
    assert.throws(() => resolve({ user: level(settings) }));
  assert.equal(calls, 0);
  for (const invalid of [{ owner: level(start) }, { app: level(start, "path/name") },
    { user: level(start, "x".repeat(129)) }, { ceilings: { unknown: bound(1) } }])
    assert.throws(() => resolve(invalid));
});
