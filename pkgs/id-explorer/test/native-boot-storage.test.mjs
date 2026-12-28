import assert from "node:assert/strict";
import test from "node:test";
import { execFile } from "node:child_process";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import { nativeBootStorage } from "../graph/native-boot-storage.mjs";

const prefix = "id.boot-cache/v1:" + "1".repeat(64) + ":";
const key = prefix + "inventory", item = prefix + "f".repeat(64);
const sealed = n => new Uint8Array(32).fill(n);
async function setup(t) {
  const dir = await mkdtemp(join(tmpdir(), "boot-native-"));
  const path = join(dir, "objects.db");
  const all = [];
  t.after(async () => {
    for (const store of all) store.close();
    await rm(dir, { recursive:true, force:true });
  });
  function open(options) {
    const store = nativeBootStorage(path,options);
    all.push(store);
    return store;
  }
  return { path, open };
}

test("a failed inventory swap restores both encrypted rows on reopen", async t => {
  const { open } = await setup(t);
  const db = open();
  await db.exclusive(prefix, () => {
    db.objects.set(key, sealed(1));
    db.objects.set(item, sealed(2));
  });
  await assert.rejects(db.exclusive(prefix, async () => {
    db.objects.delete(item);
    db.objects.set(key, sealed(3));
    throw Error("interrupted");
  }), /interrupted/);
  db.close();
  await assert.rejects(db.exclusive(prefix, () => {}), /invalid/);
  const next = open();
  await next.exclusive(prefix, () => {
    assert.deepEqual(next.objects.get(key), sealed(1));
    assert.deepEqual(next.objects.get(item), sealed(2));
  });
});

test("the active transaction cannot be borrowed by another account or a delayed operation", async t => {
  const { open } = await setup(t);
  const db = open(), other = open({ waitMs:0 });
  const pending = Promise.withResolvers();
  let stale;
  assert.throws(() => db.objects.get(key), /invalid/);
  await db.exclusive(prefix, async () => {
    stale = pending.promise.then(() => db.objects.get(key));
    assert.throws(() => db.objects.set(key, new Uint8Array(1)), /invalid/);
    assert.throws(() => db.objects.get(key.replace("111","222")), /invalid/);
    assert.throws(() => db.objects.delete(prefix+"../inventory"), /invalid/);
    assert.throws(() => db.close(), /invalid/);
    await assert.rejects(other.exclusive(prefix, () => {}), /busy/);
    await assert.rejects(db.exclusive(prefix, () => {}), /invalid/);
  });
  await db.exclusive(prefix, async () => {
    pending.resolve();
    await assert.rejects(stale, /invalid/);
  });
  await other.exclusive(prefix, () => other.objects.set(key, sealed(1)));
  await Promise.all([1,2,3].map(() => db.exclusive(prefix, async () => {
    const before = db.objects.get(key)[0];
    await Promise.resolve();
    db.objects.set(key, sealed(before+1));
  })));
  await other.exclusive(prefix, () => assert.deepEqual(other.objects.get(key), sealed(4)));
});

test("independent native processes serialize updates and an interrupted writer leaves no partial file", async t => {
  const { path, open } = await setup(t);
  const db = open();
  await db.exclusive(prefix, () => db.objects.set(key, sealed(0)));
  const url = new URL("../graph/native-boot-storage.mjs",import.meta.url);
  const source = [
    "import { nativeBootStorage } from " + JSON.stringify(url.href) + ";",
    "import { setTimeout as sleep } from 'node:timers/promises';",
    "const [,path,prefix,mode] = process.argv;",
    "const db = nativeBootStorage(path);",
    "for (let i=0; i<4; i++) await db.exclusive(prefix, async () => {",
    "  const key = prefix+'inventory';",
    "  const value = db.objects.get(key);",
    "  await sleep(8);",
    "  value.fill(value[0]+1); db.objects.set(key,value);",
    "  if (mode==='crash') {",
    "    db.objects.set(prefix+'f'.repeat(64),value);",
    "    process.exit(23);",
    "  }",
    "}); db.close();",
  ].join("\n");
  const run = mode => promisify(execFile)(process.execPath,
    ["--input-type=module","-e",source,path,prefix,mode], { timeout:15000 });
  await Promise.all([run("write"),run("write"),run("write")]);
  await assert.rejects(run("crash"), error => error.code===23);
  db.close();
  const next = open();
  await next.exclusive(prefix, () => {
    assert.deepEqual(next.objects.get(key), sealed(12));
    assert.equal(next.objects.get(item), undefined);
  });
});

test("a host opening under another process's schema lock waits without blocking the event loop", async t => {
  const { path, open } = await setup(t);
  const { DatabaseSync } = await import("node:sqlite");
  const holder = new DatabaseSync(path);
  try {
    holder.exec("BEGIN EXCLUSIVE");
    const next = open();
    const immediate = open({ waitMs:0 });
    await assert.rejects(immediate.exclusive(prefix, () => {}), /busy/);
    const write = next.exclusive(prefix, () => next.objects.set(key, sealed(7)));
    await new Promise(resolve => setTimeout(resolve, 35));
    holder.exec("ROLLBACK");
    await write;
    await immediate.exclusive(prefix, () => assert.deepEqual(immediate.objects.get(key), sealed(7)));
  } finally {
    holder.close();
  }
});
