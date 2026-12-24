import test from "node:test";
import assert from "node:assert/strict";
import { appKey } from "../community/app-keys.mjs";
import { everyday } from "../starter/tools.mjs";

test("Private app backups match the catalog, valid town slots and world bounds", () => {
  // Oracle: each catalog tool has an explicit save and a working copy.
  for (const id of everyday) {
    assert.ok(appKey("id.everyday.v1." + id), id);
    assert.ok(appKey("id.everyday.workspace.v1." + id), id);
  }
  for (let n = -1; n <= 65; n++) {
    const world = n >= 1 && n <= 64;
    assert.equal(appKey("id.loomdeep.solo.vale.v1." + n), world);
    assert.equal(appKey("id.loomdeep.hollow.v1." + n), n >= 0 && n < 3);
    assert.equal(appKey("id.loomdeep.hollow.selected.pin." + n), n >= 0 && n < 3);
    for (let track = -1; track <= 3; track++)
      assert.equal(appKey("id.vale.time.v1." + n + "." + track), world && track >= 0 && track < 3);
  }
});

test("Private app backups never accept arbitrary keys, parties, credentials or nested owner scopes", () => {
  // Oracle: even a valid key cannot match via a substring or implicit conversion.
  for (const key of [
    "id.skins.v1.pacifism/pilot", "id.pacifism.settings.v1", "id.sprite-studio.packs.v1", "id.signal-loom.best.v1",
    "id.crew.v1", "id.tables.workspace.v1", "id.sky-courier.v1", "id.reach.v1", "id.reach.sprint.v1",
    "aurora.lastRescue.v1", "aurora.wake.v1", "aurora.wake.records.v1", "id.live.personal.v1.driftline", "id-midway/players/v1",
    "id.loomdeep.lantern.LT1", "id.loomdeep.lantern.livery", "id.loomdeep.hollow.selected",
  ]) {
    assert.equal(appKey(key), true, key);
    for (const other of ["id-owner/v1/u-" + "0".repeat(64) + "/" + key, key + "\n", key + ".session", [key]]) {
      assert.equal(appKey(other), false);
    }
  }
  for (const other of [null, "__proto__", "id.loomdeep.private.v1.4", "id.loomdeep.private.v1.4.vale",
    "id.everyday.v1.token", "id.skins.v1.other/pilot", "id.loomdeep.solo.vale.v1.01",
    "id-launchpad-device", "id.crew.v1/invite", "id.vault-draft/v1/guest/secret", "id.studio.pilot.v1"]) {
    assert.equal(appKey(other), false);
  }
});
