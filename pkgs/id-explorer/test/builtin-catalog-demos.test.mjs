import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import test from "node:test";
import { catalogDemo, captureCatalogDemo, listingIds, previewCoverage } from "../scripts/builtin-catalog-demos.mjs";
import { browserFolder } from "../scripts/browser-sources.mjs";
import { formDemo } from "../scripts/builtin-form-demos.mjs";
import { gameDemo } from "../scripts/builtin-game-demos.mjs";
import { runIsolated } from "../player/isolation/sandbox.mjs";
import { paired, reportProfiles } from "./builtin-demo-profiles.mjs";
import { builtIn } from "./builtin-fixture.mjs";
import { sha } from "./release-fixture.mjs";

test("inventory separates authored inputs from missing previews and service rows", async t => {
  const registry = JSON.parse(await readFile("src/packaged.json"));
  const groups = previewCoverage(registry);
  assert.deepEqual(groups.listing.sort(), [...listingIds].sort());
  assert.deepEqual(groups.portable.map(catalogDemo), groups.portable.map(gameDemo));
  assert.deepEqual(groups.form.map(catalogDemo), groups.form.map(formDemo));
  for (const id of groups.listing) {
    const plan = catalogDemo(id);
    let elapsed = 0;
    assert.ok(plan.actions.length > 0 && plan.actions.length <= 1024, id);
    for (const event of plan.actions) {
      if (event.op === "tick") {
        assert.equal(plan.clock, "recorded", id);
        elapsed += event.interval;
        assert.equal(event.now, elapsed, id);
      } else {
        assert.equal(event.op, "input");
        assert.ok(event.text && event.participant === 1);
      }
    }
    plan.actions.length = 0;
    assert.ok(catalogDemo(id).actions.length, id);
  }
  for (const id of [...groups.missing, ...groups.services, "toString", "__proto__"])
    assert.throws(() => catalogDemo(id), /builtin-preview/);
  const steps = id => catalogDemo(id).actions.map(a => a.text ?? a.interval);
  assert.deepEqual(steps("cal-shared"), [
    "add ev1 2026-12-15 09:00 30 Sync",
    "move ev1 2026-12-15 09:00 30",
    "repeat ev1 daily 3 1",
    "repeat-wall ev1 America/New_York daily 3 1",
    "repeat ev1 off",
    "cancel-instance ev1 2026-12-15 09:00",
    "clear-instance ev1 2026-12-15 09:00",
    "move-instance ev1 2026-12-15 09:00 2026-12-16 10:00 30",
    "range 2026-12-15 7",
    "as alice",
    "viewer alice",
    "grant bob freebusy",
    "sync alice bob",
    "syncall",
  ]);
  assert.deepEqual(steps("aurora-reach"), ["w", "sail 100 100", "rescue"]);
  assert.deepEqual(steps("echo-bats"), ["d", 440, "x", 440]);
  assert.equal(catalogDemo("irc").seed, "18446744073709551615");
  assert.equal(catalogDemo("irc").clock, undefined);
  const slot = { id: "not-in-the-registry", service: false, actions: ["do this"] };
  assert.deepEqual(previewCoverage([slot]).missing, [slot.id]);
  assert.throws(() => previewCoverage([slot, slot]), /builtin-preview-entry/);
  assert.throws(() => previewCoverage([{ id: slot.id }]), /builtin-preview-entry/);
  await assert.rejects(captureCatalogDemo({ ...slot, service: true }, { record: "{}" }, {}), /builtin-form-release/);
  t.diagnostic(JSON.stringify({ forms: groups.form.length, portable: groups.portable.length,
    listings: groups.listing.length, services: groups.services.length, missing: groups.missing }));
});

// A complete check takes its roster from the source registry. An absent
// staged app must not silently shrink a shard, even when the stage is pinned.
function roster(entries) {
  const { form, portable, listing, missing } = previewCoverage(entries);
  assert.deepEqual(missing, [], "missing publisher previews: " + missing.join(", "));
  const ids = [...form, ...portable, ...listing].sort();
  assert.ok(ids.length, "empty preview roster");
  return ids;
}

function selectCatalog(request, registry, stagedEntries) {
  const match = /^@catalog(?::(0|[1-9]\d*)\/([1-9]\d*))?$/.exec(request);
  assert.ok(match, "expected @catalog or @catalog:K/N");
  const ids = roster(registry);
  if (stagedEntries) assert.deepEqual(roster(stagedEntries), ids, "staged preview roster");
  const index = Number(match[1] ?? 0), count = Number(match[2] ?? 1);
  assert.ok(index < count && count <= ids.length, "invalid preview shard");
  return ids.filter((_, i) => i % count === index);
}

test("whole-catalog selection covers every guest once and rejects incomplete stages before slicing", () => {
  const registry = ["notes-wall", "reversi", "lounge"].map(id => ({ id, service: false }));
  const stage = [...registry].reverse();
  registry.push({ id: "remote-only", service: true });
  assert.deepEqual(selectCatalog("@catalog", registry, stage), ["lounge", "notes-wall", "reversi"]);
  assert.deepEqual(selectCatalog("@catalog:0/2", registry, stage), ["lounge", "reversi"]);
  assert.deepEqual(selectCatalog("@catalog:1/2", registry), ["notes-wall"]);
  assert.throws(() => selectCatalog("@catalog:1/2", registry, [stage[0], stage[2]]), /staged preview roster/);
  assert.throws(() => selectCatalog("@catalog", registry, [...stage, stage[0]]), /builtin-preview-entry/);
  assert.throws(() => selectCatalog("@catalog", [{ id: "unlisted-app", service: false }]), /missing publisher/);
  for (const invalid of ["@catalog:1/1", "@catalog:0/4", "@catalog:1/0", "@catalog:01/2", "@catalog:0/2x"])
    assert.throws(() => selectCatalog(invalid, registry), /preview shard|expected @catalog/);
});

// For private verification against a trusted first-party browser release,
// the caller pins the catalog separately. A local build is the default.
async function stagedReader(root, pin) {
  const catalog = await readFile(join(root, "catalog.json"));
  assert.equal(sha(catalog), pin, "catalog digest");
  const entries = JSON.parse(catalog);
  previewCoverage(entries);
  const read = async id => {
    const row = entries.find(entry => entry.id === id && !entry.service);
    assert.ok(row, id);
    const bytes = await readFile(join(root, "apps", id + "-web.wasm"));
    assert.equal(sha(bytes), row.wasmSha256, id);
    return bytes;
  };
  return { entries, read };
}

const requested = process.env.ID_LISTING_DEMOS;
const { ID_LISTING_STAGE: root, ID_LISTING_CATALOG_SHA256: pin } = process.env;
if (requested && (root !== undefined || pin !== undefined))
  assert.ok(root && /^[0-9a-f]{64}$/.test(pin), "select a staged directory and its independent SHA-256 together");
const staged = requested && root && await stagedReader(root, pin);
const ids = requested?.startsWith("@catalog")
  ? selectCatalog(requested, JSON.parse(await readFile("src/packaged.json")), staged?.entries)
  : requested === "all" ? listingIds : requested ? requested.split(",") : [];
const samples = requested && process.env.ID_DEMO_PROFILE === "1" ? [] : null;
for (const id of ids) {
  const { seed, actions, clock } = catalogDemo(id);
  test("#32440 " + id + " changes the view and replays offline", async t => {
    const path = join("../id", browserFolder(id), "web");
    const bytes = new Uint8Array(staged ? await staged.read(id) : await readFile(join(path, id + "-web.wasm")));
    const source = new Uint8Array(await readFile(join(path, "main.roc")));
    const f = await builtIn(t, { storeName: id, bytes, source, seed, actions, maxBytes: 24 << 20,
      ...(clock && { clock, recordedDemoClock: true,
        privileges: () => ({ priv: { askedFor: [{ op: "time.tick" }], canAskFor: [], noAdditional: true } }),
      }),
    });
    const entry = { id, service: false, wasmSha256: sha(bytes) };
    const packet = { ...f.status.packet, bytes };
    const { object, summary } = await captureCatalogDemo(entry, packet, f.namesHost);
    assert.equal(object.id, f.demo.id);
    assert.equal(summary.steps, actions.length);
    assert.ok(summary.restored && summary.replayed);
    const run = await runIsolated({ ...packet, seed: BigInt(seed), replay: [],
      actions: [{ op: "view" }, ...actions, { op: "view" }] }, f.namesHost);
    assert.ok(run.ok, run.reason);
    assert.notEqual(run.results[0], run.results[1], id);
    assert.equal(run.events.length, 0);
    const proof = await f.index.promote(f.first, f.host, null);
    f.host.obtain = () => assert.fail("source offline");
    const retained = await f.index.open(f.first, f.host);
    assert.equal(retained.evidence, proof.evidence);
    assert.deepEqual((await retained.read(object.id)).bytes, object.bytes);
    assert.ok((await f.first.checkDemo(object.id)).summary.replayed);
    const result = { id, steps: actions.length, build: entry.wasmSha256, demo: object.id };
    if (samples) {
      assert.equal(summary.buildSha256, entry.wasmSha256);
      const rows = await paired(f, id, actions.length);
      samples.push(...rows);
      result.variant = rows[0].variantHash;
    }
    t.diagnostic(JSON.stringify(result));
  });
}

if (samples) test("report complete build pairs separately for each cache state", t => reportProfiles(t, samples, ids));
