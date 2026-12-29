import assert from "node:assert/strict";
import test from "node:test";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkGuest, checkLaunch, checkScripts } from "./catalog-runtime.mjs";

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
  const scripts = await checkLaunch(root,entry);
  await writeFile(scripts[0], 'import {run} from "/try/guest.mjs"; run();');
  await assert.rejects(checkScripts(root,scripts), /guest\.mjs/);
  await writeFile(join(root,"guest.mjs"), 'export function run() {}');
  await checkScripts(root,scripts);
  await writeFile(scripts[0], 'import "../../outside.mjs?v=1";');
  await assert.rejects(checkScripts(root,scripts), /unstaged module/);
  await writeFile(scripts[0], 'import "../missing.mjs?v=1";');
  await assert.rejects(checkScripts(root,scripts), /missing/);
  await writeFile(scripts[0], 'import {run} from "../guest.mjs?v=public1#entry"; run();');
  await checkScripts(root,scripts);
  await writeFile(join(root,"guest.mjs"), 'export const unrelated = 1;');
  await assert.rejects(checkScripts(root,scripts), /run/);
  for (const launch of ["/try/player/?app=checkers", "/try/player/?app=chess&app=checkers",
    "/try/platforms/?id=other", "/try/../private/", "https://elsewhere.invalid/try/", "/try/#unrelated"]) {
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
  checkGuest({...app,wantsRaw: () => "{}"});
  for (const raw of ["null", "[]", '{"requests":null}', '{"subscribe":"all"}']) {
    assert.throws(() => checkGuest({...app,wantsRaw: () => raw}), /invalid host/);
  }
  assert.throws(() => checkGuest({...app,restore: () => {}}), /restoring/);
  seed = 1n;
  checkGuest({...app, snapshot: () => "", restore: () => { seed = 3n; }});
  assert.throws(() => checkGuest({...app, snapshot: () => null}), /invalid snapshot/);
});
