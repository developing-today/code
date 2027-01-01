import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { cartridgeDocument } from "../offline-machines.mjs";

test("oracle: deterministic recovery archive preserves verified capture and refuses modified bytes", async t => {
  const dir = await mkdtemp(join(tmpdir(), "cabinet-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const page = join(dir, "cartridges.download");
  const script = name => fileURLToPath(new URL("../../id/scripts/" + name, import.meta.url));
  const pack = script("package-cartridge-recovery.py");
  const verify = script("preservation-fixture.py");
  const file = name => join(dir, name + ".zip");
  const html = await cartridgeDocument();
  await writeFile(page, html);
  for (const name of ["first", "second"]) execFileSync("python3", [pack, page, file(name)]);
  assert.deepEqual(await readFile(file("first")), await readFile(file("second")));
  assert.equal(spawnSync("python3", [pack, page, file("first")]).status, 1);
  for (const [args, name] of [
    [[], "STAGED-HTML"], [[page], "NEW-ARCHIVE.zip"],
    [["--bad", file("none")], "--bad"], [[page, "--output=bad.zip"], "--output=bad.zip"],
    [[page, "wrong.ext"], "wrong.ext"], [[page, file("none"), "extra"], "extra"],
  ]) {
    const result = spawnSync("python3", [pack, ...args], { encoding: "utf8" });
    assert.equal(result.status, 2, result.stderr);
    assert.ok(result.stderr.includes(name), result.stderr);
  }
  await assert.rejects(readFile(file("none")), { code: "ENOENT" });
  execFileSync("python3", ["-m", "zipfile", "-e", file("first"), dir]);
  const root = join(dir, "offline-recovery-v1");
  const consoleFile = join(root, "cartridges/ID-Cartridges.html");
  assert.equal(await readFile(consoleFile, "utf8"), html);
  assert.equal(await readFile(join(root, "cartridges/notices/THIRD_PARTY_NOTICES.md"), "utf8"),
    await readFile(new URL("../platforms/notices/THIRD_PARTY_NOTICES.md", import.meta.url), "utf8"));
  const manifest = JSON.parse(await readFile(join(root, "manifest.json"), "utf8"));
  assert.equal(manifest.components.find(c => c.id === "offline-cartridges").files.length, 24);
  execFileSync("python3", [verify, "verify", root]);
  execFileSync("python3", [verify, "export-calc-save", root]);
  await writeFile(consoleFile, html + "!");
  assert.equal(spawnSync("python3", [verify, "verify", root]).status, 1);
});
