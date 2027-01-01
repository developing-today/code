import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { BUILTIN_SYSTEMS } from "../platforms/system-registry.mjs";

const root = fileURLToPath(new URL("../", import.meta.url));
const host = readFileSync(new URL("../../id/cartridges/host.mjs", import.meta.url), "utf8");
const hash = bytes => createHash("sha256").update(bytes).digest("hex");
function launch(id, commands) {
  const input = Buffer.concat(commands.flatMap(command => {
    const bytes = Buffer.from(JSON.stringify(command));
    const header = Buffer.alloc(4);
    header.writeUInt32BE(bytes.length);
    return [header, bytes];
  }));
  return spawnSync(process.execPath, [
    "--permission", "--allow-fs-read=" + root, "--no-addons",
    "--input-type=module", "--eval", host, "--", root, id,
  ], { input, timeout: 30000, maxBuffer: 32 * 1024 * 1024, env: {} });
}

test("oracle: the restricted shell host cannot select a module by path or bypass fixture size limits", () => {
  for (const [id, size, expected] of [["../wasm4", 0, /Unknown machine/], ["nes", -1, /Invalid cartridge size/]]) {
    const result = launch(id, [{ op: "load", size }]);
    assert.equal(result.status, 1);
    assert.match(result.stderr.toString(), expected);
    assert.equal(result.stdout.length, 0);
  }
});

test("oracle: all 25 public systems display their attributed fixture and restore identical saved pixels", async t => {
  assert.equal(BUILTIN_SYSTEMS.length, 25);
  for (const { systemId, profileId, adapterModule } of BUILTIN_SYSTEMS) {
    await t.test(systemId, () => {
      const result = launch(systemId, [
        { op: "load", size: 0 }, { op: "pause" }, { op: "frame" },
        { op: "save" }, { op: "frame", step: true, down: ["ArrowRight"], up: ["ArrowRight"] },
        { op: "restore" }, { op: "quit" },
      ]);
      assert.equal(result.status, 0, result.error?.message ?? result.stderr.toString());
      let bytes = result.stdout;
      const next = () => {
        const size = bytes.readUInt32BE();
        const meta = JSON.parse(bytes.subarray(4, size + 4));
        const end = 4 + size + meta.width * meta.height * 4;
        assert.ok(end > 4 + size && end <= bytes.length);
        const pixels = hash(bytes.subarray(4 + size, end));
        bytes = bytes.subarray(end);
        return { ...meta, pixels };
      };
      const first = next();
      assert.equal(first.systemId, systemId);
      assert.equal(first.profile, profileId);
      assert.ok(first.notice && first.credit);
      const family = adapterModule.split("/").pop().split(".")[0];
      const fixtures = JSON.parse(readFileSync(
        new URL("../platforms/fixtures/" + family + "/manifest.json", import.meta.url), "utf8"));
      assert.ok(fixtures.some(e => e.systemId === systemId && !e.quirks?.negativeFixture &&
        e.sha256 === first.guestHash));
      assert.equal(next().paused, true);
      assert.equal(next().pixels, first.pixels);
      const save = next();
      assert.equal(save.saved, true);
      assert.equal(next().paused, true);
      assert.equal(next().pixels, save.pixels);
      assert.equal(bytes.length, 0);
    });
  }
});
