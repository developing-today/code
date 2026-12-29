// Usage: node test/vale-cloud.mjs (no arguments), after staging on Fleet.
// Oracles: pure Vale projections, real SQLite statement rollback and exact
// LR2 bytes. The public router may resolve seats but never drives the clock.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { Realm, routeRealm, serveRealm } from "../src/realms.mjs";
import { actVale, createVale, projectVale } from "../realms/vale-rules.mjs";

if (process.argv.length !== 2) throw new Error("Usage: node test/vale-cloud.mjs");
const module = new WebAssembly.Module(readFileSync("built/try/realms/realm.wasm"));
const origin = "https://id.test";
const actor = i => ({ id: "u-" + i.toString(16).padStart(64, "0") });
const objects = new Map();
const store = {
  idFromName: n => n,
  get(id) {
    const room = objects.get(id);
    return { fetch: (url, init) => serveRealm(room.host, room.state, store, new Request(url, init), module) };
  },
};
const now = 1_800_000_000_000;
function create(world, size) {
  const db = new DatabaseSync(":memory:");
  const id = store.idFromName("loomdeep-v1-" + world);
  const sql = {exec(query, ...params) {
    const rows = db.prepare(query).all(...params);
    return {toArray: () => rows};
  }};
  const realm = new Realm(sql, module, world);
  const room = {db, state: {id, storage: {sql}}, host: {realm}};
  objects.set(id, room);
  for (let i = 1; i <= size; i++) {
    const response = realm.play(actor(i).id, {command:"join", version:0}, now);
    assert.equal(response.status, 200);
    response.body.cancel();
  }
  return room;
}

function read(i, world = 3, tag) {
  const headers = tag ? {"If-None-Match":tag} : {};
  const request = new Request(origin + "/try/realms/api?world=" + world + "&vale=1", {headers});
  return routeRealm(request, store, i ? actor(i) : null);
}
function post(i, order, world = 3, headers = {}) {
  const body = JSON.stringify(order);
  return routeRealm(new Request(origin + "/try/realms/api?world=" + world + "&vale=1", {
    method:"POST", headers:{origin,"Content-Type":"application/json","Content-Length":String(Buffer.byteLength(body)),...headers}, body,
  }), store, i ? actor(i) : null);
}
const join = version => ({command:"talk mira", version});
const ok = async response => {
  assert.equal(response.status, 200);
  return response.json();
};
const project = (state, seat) => JSON.parse(JSON.stringify(projectVale(state, seat)));
const town = create(3, 512);
const other = create(4, 1);
const original = () => town.db.prepare("SELECT data FROM realm WHERE slot=1").get().data;
const untouched = original();
const persisted = () => town.db.prepare("SELECT seat,data FROM realm_vale ORDER BY seat").all();
let expected = createVale(3);
assert.equal((await read(0)).status, 401);
assert.equal((await read(513)).status, 403);
assert.equal((await read(2,4)).status, 403);
assert.equal((await read(1,65)).status, 400);
const response = await read(1);
const tag = response.headers.get("ETag");
assert.ok(tag);
const first = await ok(response);
assert.deepEqual(first.view, project(expected, 1));
assert.equal((await read(1,3,tag)).status, 304);
assert.equal((await read(2,3,tag)).status, 200);
assert.equal((await read(513,3,tag)).status, 403);
assert.equal((await read(0,3,tag)).status, 401);
const neighbor = await ok(await read(1,4));
assert.equal((await post(1,join(neighbor.version))).status, 409);
assert.equal((await post(1,join(first.version),4)).status, 409);
assert.equal((await post(0,join(first.version))).status, 401);
assert.equal((await post(513,join(first.version))).status, 403);
assert.equal((await post(1,join(first.version),3,{origin:"https://elsewhere.test"})).status, 403);
assert.equal((await post(1,join(first.version),3,{"Content-Length":"257"})).status, 413);
for (const invalid of [{...join(first.version), seat:2}, {...join(first.version), players:{}},
  ...["", "x".repeat(81), "gift 2\n", "Give", "owner:1", null].map(command => ({command, version:first.version}))])
  assert.equal((await post(1,invalid)).status, 400);
assert.equal((await post(1,{command:"invalid",version:first.version})).status, 422);

// Every pair of mismatched seats is stale, including the last one. The
// permutation wraps through the 512-seat boundary for four distinct strides.
const versions = [];
for (let n = 1; n <= 512; n++) {
  const {view, version} = await ok(await read(n));
  assert.equal(view.me, n);
  assert.ok(!JSON.stringify(view).includes(actor(n).id));
  versions.push(version);
}
assert.equal(new Set(versions).size, 512);
for (const stride of [1, 127, 256, 511]) {
  for (let n = 0; n < versions.length; n++) {
    const wrong = versions[(n + stride) % versions.length];
    assert.equal(town.host.realm.playVale(actor(n+1).id, join(wrong), now).status, 409);
  }
}
assert.deepEqual(persisted(), []);
const race = await Promise.all([post(1,join(first.version)), post(1,join(first.version))]);
assert.deepEqual(race.map(r=>r.status).sort(), [200,409]);
const accepted = await ok(race.find(r=>r.status===200));
expected = actVale(expected,1,"talk mira").state;
assert.deepEqual(accepted.view, project(expected,1));
assert.equal((await read(1,3,tag)).status, 200);
assert.equal((await post(512,join(versions[511]))).status, 409);
const far = await ok(await read(512));
const before = persisted();
assert.deepEqual(before.map(r=>r.seat), [0,1]);

// Force an exception after the town row would be replaced. The same
// version must still be valid when retrying, both warm and after reopen.
town.db.exec("CREATE TRIGGER reject_player BEFORE INSERT ON realm_vale WHEN NEW.seat=512 BEGIN SELECT RAISE(ABORT,'planned fault'); END");
assert.throws(() => town.host.realm.playVale(actor(512).id, join(far.version), now), /planned fault/);
assert.deepEqual(persisted(), before);
assert.deepEqual(await ok(await read(512)), far);
town.db.exec("DROP TRIGGER reject_player");
town.host = {};
assert.deepEqual(await ok(await read(512)), far);
const second = await ok(await post(512,join(far.version)));
expected = actVale(expected,512,"talk mira").state;
assert.deepEqual(second.view, project(expected,512));
assert.deepEqual(persisted().map(r=>r.seat), [0,1,512]);
assert.equal(persisted()[1].data, before[1].data);
town.host = {};
assert.deepEqual((await ok(await read(1))).view, project(expected,1));
assert.deepEqual(await ok(await read(512)), {view:second.view,version:second.version});
assert.deepEqual(await ok(await read(1,4)), neighbor);
assert.equal(original(), untouched);

// Inventory conservation is independent of the projection oracle. Reject
// the recipient's write after the sender's debit, then retry exactly once.
await ok(await post(2,join((await ok(await read(2))).version)));
const hall = await ok(await read(1));
const wood = await ok(await post(1,{command:"gather wood1",version:hall.version}));
assert.equal(wood.view.player.bag.wood, 2);
assert.equal((await ok(await read(2))).view.player.bag.wood, 0);
const gift = {command:"gift 2 wood",version:wood.version};
const stocked = persisted();
town.db.exec("CREATE TRIGGER refuse_gift BEFORE INSERT ON realm_vale WHEN NEW.seat=2 BEGIN SELECT RAISE(ABORT,'gift failed'); END");
assert.throws(() => town.host.realm.playVale(actor(1).id, gift, now), /gift failed/);
assert.deepEqual(persisted(), stocked);
town.db.exec("DROP TRIGGER refuse_gift");
town.host = {};
const sent = await ok(await post(1,gift));
assert.equal(sent.view.player.bag.wood, 1);
assert.equal((await post(1,gift)).status, 409);
town.host = {};
for (const id of [1,2]) assert.equal((await ok(await read(id))).view.player.bag.wood, 1);
assert.equal(persisted().at(-1).data, stocked.at(-1).data);
assert.equal(original(), untouched);

// The one timber on consignment is a single claim. Exactly one buyer
// pays, the seller receives the full price, no crowns or timber appear.
const placeOrder = async (seat, command) => {
  const {version} = await ok(await read(seat));
  return ok(await post(seat, {command, version}));
};
await placeOrder(1, "gather wood2");
await placeOrder(1, "gather stone1");
const built = await placeOrder(1, "build market");
assert.equal(built.view.levels.market, 1);
const listed = await placeOrder(2, "offer wood 2");
assert.equal(listed.view.lots.length, 1);
assert.equal(listed.view.player.bag.wood, 0);
const buyers = [1,512];
const quotes = await Promise.all(buyers.map(async id => ok(await read(id))));
const trade = "take " + listed.view.lots[0].id;
const purchases = await Promise.all(buyers.map((id, i) =>
  post(id, {command:trade, version:quotes[i].version})));
assert.deepEqual(purchases.map(r=>r.status).sort(), [200,409]);
town.host = {};
const sale = await ok(await read(2));
assert.equal(sale.view.lots.length, 0);
assert.equal(sale.view.player.coin, listed.view.player.coin + 2);
assert.equal(sale.view.player.bag.wood, 0);
for (const [i, id] of buyers.entries()) {
  const {view} = await ok(await read(id));
  const won = Number(purchases[i].status === 200);
  assert.equal(view.player.coin, quotes[i].view.player.coin - 2 * won);
  assert.equal(view.player.bag.wood, quotes[i].view.player.bag.wood + won);
}
assert.equal((await post(1,{command:trade,version:(await ok(await read(1))).version})).status, 422);
assert.deepEqual(await ok(await read(2)), sale);
assert.deepEqual(await ok(await read(1,4)), neighbor);
assert.equal(original(), untouched);

// Cooperative construction, private friendship and appearance survive a cold
// object reopen. Only the seat receiving supplies can clear that request.
await placeOrder(2,"dress 216");
await placeOrder(2,"reply mira 1");
await placeOrder(2,"request wood");
await placeOrder(512,"gather wood3");
const donor=await placeOrder(512,"gift 2 wood");
const seen=donor.view.neighbors.find(n=>n.id===2);
assert.equal(seen.look,216);
assert.equal(seen.request,null);
assert.equal("bonds" in seen,false);
await placeOrder(2,"plan plot1 mill");
await placeOrder(512,"supply plot1 wood");
await placeOrder(1,"gather stone2");
const building=await placeOrder(1,"supply plot1 stone");
assert.equal(building.view.plots.plot1.level,1);
assert.deepEqual(building.view.plots.plot1.loads,[[2,"wood"],[512,"wood"],[1,"stone"]]);
assert.equal((await post(1,{command:"trim plot1 jade",version:building.version})).status,422);
const trimmed=await placeOrder(2,"trim plot1 jade");
town.host={};
const after=(await ok(await read(2))).view;
assert.deepEqual(after,trimmed.view);
assert.equal(after.player.bonds.mira.path,1);
assert.equal(after.plots.plot1.trim,"jade");
assert.equal(after.player.look,216);
assert.equal((await ok(await read(512))).view.plots.plot1.trim,"jade");
assert.deepEqual(await ok(await read(1,4)),neighbor);
assert.equal(original(),untouched);
console.log("VALE PUBLIC verified 3 shared builders, wardrobe, requests and private friendships after cold reopen");

// A missing player row must never be treated as an empty game or
// silently replaced by a later write.
town.db.exec("DELETE FROM realm_vale WHERE seat=1");
const damaged = persisted();
const cold = new Realm(town.state.storage.sql, module, 3);
assert.throws(() => cold.playVale(actor(512).id, join(second.version), now), /Incomplete vale save/);
assert.deepEqual(persisted(), damaged);
assert.equal(original(), untouched);
town.db.close();
other.db.close();
console.log("VALE CLOUD verified 512 owners, 2048 wrong-seat versions, atomic gift, contested purchase, rollback, cold reopen and world isolation");
