import assert from "node:assert/strict";
import { test } from "node:test";
import { Catalog } from "../src/catalog.mjs";
import { catalogDb } from "./catalog-db.mjs";

const actor = n => ({ id: "u-" + n.toString(16).padStart(64, "0"), admin: false });
const admin = { ...actor(0), admin: true };
const alice = actor(1);
const bob = actor(2);
const seeds = [
  { id: "tool", namespace: "id", name: "Title", shards: 3, featured: true,
    asset: "/try/tool.wasm", filename: "tool.wasm" },
  { id: "view", namespace: "id", name: "Read", shards: 1, launch: "/try/" },
];
const upload = (namespace, name = "Title", extra = {}) => ({
  op: "publish", listing: { namespace, name, shards: 3, ...extra },
  bytes: new Uint8Array([4, 6, 9]).buffer, sha256: "a".repeat(64), filename: "tool.roc",
});

function setup(t) {
  const db = catalogDb();
  t.after(db.close);
  const catalog = new Catalog(db.sql, seeds);
  return {
    read: (user = alice, now) => catalog.read(user, now),
    write: (...args) => db.transactionSync(() => catalog.write(...args)),
    download: id => db.transactionSync(() => catalog.download(id)),
    reopen: () => new Catalog(db.sql, seeds),
  };
}

test("oracle: each NFC name has one independent release per authorized namespace", t => {
  const { read, write, download, reopen } = setup(t);
  const { id } = write(alice, upload(alice.id, "Title", {
    id: "tool", featured: true, downloads: 8, peak: 50, asset: "/try/",
    launch: "https://example.com/path",
  }));
  const other = write(bob, upload(bob.id));
  assert.notEqual(id, other.id);
  assert.notEqual(id, "tool");
  const listing = read().listings.find(row => row.id === id);
  assert.equal(listing.featured, false);
  assert.equal(listing.downloads, 0);
  assert.equal(listing.peak, 0);
  assert.equal(listing.asset, undefined);
  assert.equal(listing.launch, "https://example.com/path");
  assert.equal(listing.bytes, undefined);
  assert.equal(read().aliases.Title, "tool");
  assert.throws(() => write(alice, upload(bob.id)), { status: 403 });
  assert.throws(() => write(admin, upload("id")), { status: 403 });
  assert.throws(() => write({ id: "id" }, upload("id")), { status: 403 });
  for (const name of ["café/🐋", "Cafe\u0301/🐋", "../item", "__proto__", "x\t🪐", "名稱"]) {
    const result = write(alice, upload(alice.id, name.normalize("NFD")));
    assert.deepEqual(write(alice, upload(alice.id, name.normalize("NFC"))), result);
  }
  assert.equal(read().listings.length, seeds.length + 8);
  assert.deepEqual(download("tool"), { asset: "/try/tool.wasm", filename: "tool.wasm" });
  assert.throws(() => download("view"), { status: 404 });
  assert.throws(() => download("absent"), { status: 404 });
  assert.deepEqual(download(id), { bytes: upload(alice.id).bytes, filename: "tool.roc" });
  const replacement = { ...upload(alice.id), bytes: new Uint8Array([7]).buffer, filename: "new.roc" };
  assert.deepEqual(write(alice, replacement), { id });
  assert.deepEqual(download(id), { bytes: replacement.bytes, filename: "new.roc" });
  const restored = reopen().read(alice);
  assert.equal(restored.listings.find(row => row.id === id).downloads, 2);
  assert.equal(restored.listings.find(row => row.id === other.id).downloads, 0);
  assert.equal(restored.listings[0].downloads, 1);
  assert.equal(restored.listings[1].downloads, 0);
});

test("oracle: only a current publisher can replace a group release, only admins curate", t => {
  const { read, write, reopen } = setup(t);
  const namespace = "g-open";
  const grant = { op: "grant", namespace, member: alice.id };
  const revoke = { ...grant, op: "revoke" };
  for (const command of [grant, revoke, { op: "feature", id: "tool", featured: false },
    { op: "alias", id: "tool", alias: "x" }, { ...upload(namespace), admin: true }]) {
    assert.throws(() => write(alice, command), { status: 403 });
  }
  for (const invalid of ["id", bob.id, "g-", "g-a/b"]) {
    assert.throws(() => write(admin, { ...grant, namespace: invalid }), { status: 400 });
  }
  write(admin, grant);
  write(admin, grant);
  assert.deepEqual(read(admin).groups, [{ namespace, members: [alice.id] }]);
  assert.deepEqual(read().groups, []);
  assert.deepEqual(read().namespaces, [alice.id, namespace]);
  assert.deepEqual(read(bob).namespaces, [bob.id]);
  assert.throws(() => write(admin, upload(namespace)), { status: 403 });
  const { id } = write(alice, upload(namespace));
  write(admin, { op: "feature", id, featured: true });
  write(admin, { op: "feature", id: "tool", featured: false });
  for (const alias of ["Title", "__proto__", "a/b", "cafe\u0301"]) {
    write(admin, { op: "alias", id, alias });
    assert.equal(read().aliases[alias.normalize("NFC")], id);
  }
  write(admin, revoke);
  assert.throws(() => write(alice, upload(namespace)), { status: 403 });
  write(admin, { ...grant, member: bob.id });
  assert.deepEqual(write(bob, upload(namespace)), { id });
  write(admin, { op: "alias", id: "", alias: "Title" });
  const saved = reopen().read(alice);
  assert.equal(saved.aliases.Title, undefined);
  assert.equal(saved.aliases["a/b"], id);
  assert.equal(saved.listings[0].featured, false);
  assert.equal(saved.listings.find(row => row.id === id).featured, true);
  assert.throws(() => write(admin, { op: "alias", id: "missing", alias: "Read" }), { status: 404 });
  assert.equal(read().aliases.Read, "view");
});

test("oracle: bounded writes reject invalid commands without corrupting the last release", t => {
  const { read, write, download } = setup(t);
  const { id } = write(alice, upload(alice.id));
  for (const name of ["", "   ", "\0", "\uD800", "a".repeat(257)]) {
    assert.throws(() => write(alice, upload(alice.id, name)), { status: 400 });
  }
  for (const shard of [0, 1.5, "1", 4]) {
    assert.throws(() => write(alice, { op: "ping", id, shard }), { status: 400 });
  }
  assert.throws(() => write(alice, { ...upload(alice.id), bytes: new ArrayBuffer(1048577) }), { status: 413 });
  assert.throws(() => write(alice, upload(alice.id, "Title", { pages: "x".repeat(65536) })), { status: 413 });
  for (let n = 1; n < 64; n++) write(alice, upload(alice.id, String(n)));
  assert.throws(() => write(alice, upload(alice.id, "overflow")), { status: 409 });
  assert.deepEqual(write(alice, upload(alice.id)), { id });
  assert.equal(read().listings.length, 66);
  assert.deepEqual(download(id).bytes, upload(alice.id).bytes);
});

test("oracle: live and peak counts match a lease model over 2,000 generated events", t => {
  const { read, write } = setup(t);
  const visitors = new Set();
  const leases = new Map();
  let peak = 0, shardPeak = 0, now = 0;
  let state = 1932;
  const draw = limit => {
    state = (Math.imul(1664525, state) + 1013904223) >>> 0;
    return Math.floor(state / 4294967296 * limit);
  };
  for (let step = 0; step < 2000; step++) {
    const user = actor(draw(15));
    const shard = draw(3) + 1;
    const op = draw(4) ? "ping" : "leave";
    now += draw(16000);
    write(user, { op, id: "tool", shard }, now);
    if (op === "ping") {
      visitors.add(user.id);
      leases.set(user.id, { shard, expires: now + 90000 });
    } else if (leases.get(user.id)?.shard === shard) leases.delete(user.id);
    const occupied = {};
    for (const [key, lease] of leases) {
      if (lease.expires <= now) leases.delete(key);
      else occupied[lease.shard] = (occupied[lease.shard] ?? 0) + 1;
    }
    peak = Math.max(peak, leases.size);
    shardPeak = Math.max(shardPeak, ...Object.values(occupied));
    if (step % 11 === 0 || step === 1999) {
      const [row, other] = read(alice, now).listings;
      assert.equal(row.active, leases.size);
      assert.equal(row.users, visitors.size);
      assert.equal(row.peak, peak);
      assert.equal(row.shardPeak, shardPeak);
      assert.deepEqual(row.activeByShard, occupied);
      assert.equal(other.users, 0);
    }
  }
  const expired = read(alice, now + 90000).listings[0];
  assert.equal(expired.active, 0);
  assert.equal(expired.peak, peak);
  assert.equal(expired.shardPeak, shardPeak);
});

test("oracle: admin suspension hides aliases and bytes until explicitly restored",t=>{
  const {read,write,download} = setup(t);
  const {id} = write(alice,upload(alice.id));
  write(admin,{op:"alias",id,alias:"a"});
  const hide = {op:"hide",id,hidden:true};
  assert.throws(()=>write(bob,hide),{status:403});
  write(admin,hide);
  assert.equal(read(bob).aliases.a,undefined);
  assert.equal(read(alice).listings.some(x=>x.id===id),false);
  assert.equal(read(admin).listings.find(x=>x.id===id).hidden,true);
  assert.throws(()=>download(id),{status:404});
  assert.throws(()=>write(bob,{op:"ping",id,shard:1}),{status:404});
  write(alice,upload(alice.id));
  assert.throws(()=>download(id),{status:404});
  write(admin,{...hide,hidden:false});
  assert.equal(read(bob).aliases.a,id);
  assert.equal(download(id).filename,"tool.roc");
});

test("oracle: private bookmarks follow publisher releases across devices, never an alias or guest", t => {
  const {read, write, reopen} = setup(t);
  const {id} = write(bob, upload(bob.id, "Chess", {version:"1"}));
  const save = {op:"bookmark",id,owner:alice.id,saved:true,version:"1",digest:"a".repeat(64)};
  write(alice, save);
  write(alice, save);
  const original = [{id,version:"1",digest:save.digest}];
  assert.deepEqual(reopen().read(alice).library,original);
  for (const other of [bob,admin,{...alice,guest:true}]) {
    assert.deepEqual(read(other).library,[]);
    assert.throws(()=>write(other, save),/account changed|Sign in/);
  }
  write(admin,{op:"alias",alias:"Chess",id:"tool"});
  write(bob,{...upload(bob.id, "Chess",{version:"1"}),sha256:"b".repeat(64)});
  assert.deepEqual(read(alice).library, original);
  assert.throws(()=>write(alice,save),/release changed/);
  write(admin,{op:"hide",id,hidden:true});
  assert.deepEqual(read(alice).library,[]);
  assert.throws(()=>write(alice,save),/unavailable/);
  write(admin,{op:"hide",id,hidden:false});
  write(alice,{...save,digest:"b".repeat(64)});
  assert.equal(read(alice).library[0].digest,"b".repeat(64));
  write(alice,{...save,saved:false});
  assert.deepEqual(reopen().read(alice).library,[]);
  assert.throws(()=>write(alice,{...save,id:"missing"}),/Unknown listing/);
  write(alice,{...save,id:"view",version:"",digest:null});
  assert.deepEqual(read(alice).library,[{id:"view",version:"",digest:null}]);
});

test("oracle: publisher follows are private and independent of aliases, versions and grants",t=>{
  const {read,write,reopen} = setup(t);
  const namespace = "g-studio";
  write(admin,{op:"grant",namespace,member:bob.id});
  const {id} = write(bob,upload(namespace));
  const follow = {op:"follow",namespace,id,following:true,owner:alice.id};
  write(alice,follow);
  write(alice,follow);
  write(admin,{op:"alias",alias:"Title",id:"tool"});
  write(bob,upload(namespace,"Title",{version:"2"}));
  assert.deepEqual(reopen().read(alice).following,[namespace]);
  assert.deepEqual(read(alice).namespaces,[alice.id]);
  assert.throws(()=>write(alice,upload(namespace)),{status:403});
  for (const other of [bob,admin,{...alice,guest:true}]) {
    assert.deepEqual(read(other).following,[]);
    assert.throws(()=>write(other,follow),/account changed|Sign in/);
  }
  assert.throws(()=>write(alice,{...follow,namespace:bob.id}),{status:404});
  assert.throws(()=>write(alice,{...follow,following:1}),{status:400});
  write(admin,{op:"hide",id,hidden:true});
  assert.deepEqual(read(alice).following,[]);
  assert.throws(()=>write(alice,follow),{status:404});
  const next = write(bob,upload(namespace,"Another"));
  assert.deepEqual(read(alice).following,[namespace]);
  write(alice,{...follow,id:next.id,following:false});
  assert.deepEqual(reopen().read(alice).following,[]);
});

test("friendly aliases retain stable app IDs and respect catalog overrides", t => {
  const db = catalogDb();
  t.after(db.close);
  const apps = ["irc", "phpbb", "obsidian"].map(id => ({ ...seeds[0], id, name: id }));
  const catalog = new Catalog(db.sql, apps);
  assert.deepEqual(catalog.read(alice).aliases, {
    irc: "irc", phpbb: "phpbb", obsidian: "obsidian", chat: "irc", forums: "phpbb", vault: "obsidian",
  });
  db.transactionSync(() => catalog.write(admin, { op: "alias", alias: "chat", id: "" }));
  db.transactionSync(() => catalog.write(admin, { op: "alias", alias: "forums", id: "irc" }));
  const reopened = new Catalog(db.sql, apps).read(alice);
  assert.equal(reopened.aliases.chat, undefined);
  assert.equal(reopened.aliases.forums, "irc");
  assert.equal(reopened.aliases.phpbb, "phpbb");
});

test("oracle: 4,096 live accounts renew without any occupancy aggregation", t => {
  const db = catalogDb();
  t.after(db.close);
  let aggregates = 0, statements = 0;
  const catalog = new Catalog({exec(sql,...params) {
    statements++;
    if (/count\s*\(|group by/i.test(sql)) aggregates++;
    return db.sql.exec(sql,...params);
  }}, seeds);
  const total = 4096;
  const ping = (n,now,shard = n%3+1) => db.transactionSync(()=>
    catalog.write(actor(n),{op:"ping",id:"tool",shard},now));
  for (let n=0;n<total;n++) ping(n,1000);
  aggregates = statements = 0;
  const start = performance.now();
  for (let n=0;n<total;n++) ping(n,31000);
  const elapsed = performance.now()-start;
  t.diagnostic(JSON.stringify({sequentialSqliteRenewals:total,elapsedMs:Math.round(elapsed),statements,aggregates}));
  assert.equal(aggregates,0);
  assert.ok(statements <= total*3);
  const row = now=>new Catalog(db.sql,seeds).read(alice,now).listings[0];
  const full = row(91000);
  assert.equal(full.active,total);
  assert.equal(full.peak,total);
  assert.equal(full.users,total);
  assert.equal(full.shardPeak,1366);
  ping(1,92000,1);
  assert.equal(row(92000).shardPeak,1367);
  assert.equal(row(121000).active,1);
  // At exactly TTL the same shard is a rejoin, not a renewal.
  aggregates = 0;
  ping(0,121000);
  assert.ok(aggregates>0);
  assert.equal(row(121000).active,2);
  assert.equal(row(211000).active,0);
});
