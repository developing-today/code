import assert from "node:assert/strict";
import test from "node:test";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkGuest, checkLaunch } from "./catalog-runtime.mjs";

test("launch oracle: valid local script and module required for the advertised player ID", async t => {
  const root = await mkdtemp(join(tmpdir(), "catalog-check-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  await mkdir(join(root,"player"));
  const entry = { id:"chess", launch:"/try/player/?app=chess", asset:"/try/player/chess.wasm" };
  await writeFile(join(root,"player/index.html"), '<body><script type="module" src="./main.mjs"></script>');
  await assert.rejects(checkLaunch(root,entry), /main\.mjs/);
  await writeFile(join(root,"player/main.mjs"), "export {};");
  await writeFile(join(root,"player/chess.wasm"), "");
  await assert.rejects(checkLaunch(root,entry), /empty/);
  await writeFile(join(root,"player/chess.wasm"), "fixture");
  await checkLaunch(root,entry);
  for (const launch of ["/try/player/?app=checkers", "/try/player/?app=chess&app=checkers",
    "/try/../private/", "https://elsewhere.invalid/try/", "/try/#unrelated"]) {
    await assert.rejects(checkLaunch(root,{...entry,launch}), /target|route|outside|wrong Everyday/);
  }
});

test("guest oracle: seed reset separates live state from a real recovery", () => {
  let seed = 1n;
  const app = {
    view: () => String(seed), layout: () => "compact", recordsRaw: () => "{}",
    wantsRaw: () => '{"subscribe":[],"requests":[]}', snapshot: () => String(seed),
    reset: n => { seed = n; }, restore: saved => { seed = BigInt(saved); },
  };
  checkGuest(app);
  assert.equal(seed, 1n);
  assert.throws(() => checkGuest({...app,layout: () => "  "}), /blank compact/);
  assert.throws(() => checkGuest({...app,wantsRaw: () => "{}"}), /invalid host/);
  assert.throws(() => checkGuest({...app,restore: () => {}}), /restoring/);
});
