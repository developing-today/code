// Usage: node --test test/vale-rules.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import * as V from "../realms/vale-rules.mjs";

// Relaunch from the serialized save after every accepted command, including
// mid-encounter. A rejected command must leave even shared objects untouched.
function game(world = 17) {
  let state = V.createVale(world);
  const hero = (id = 1) => V.projectVale(state, id).player;
  function attempt(cmd, id = 1) {
    const prior = JSON.stringify(state);
    let result;
    try {
      result = V.actVale(state, id, cmd);
    } catch (error) {
      assert.equal(JSON.stringify(state), prior, "partial write on refusal: " + cmd);
      assert.equal(error.constructor, Error, cmd);
      assert.ok(error.message);
      return false;
    }
    assert.equal(JSON.stringify(state), prior, "mutated original: " + cmd);
    assert.equal(result.state.rev, state.rev + 1, cmd);
    assert.ok(typeof result.message === "string" && result.message.length, cmd);
    state = JSON.parse(JSON.stringify(result.state));
    assert.deepEqual(state, result.state, cmd);
    assert.equal(V.validateVale(state, world), true, cmd);
    return true;
  }
  return {
    get state() {return state;}, hero, attempt,
    do: (cmd, id) => assert.equal(attempt(cmd, id), true, "refused " + cmd),
    deny: (cmd, id) => assert.equal(attempt(cmd, id), false, "accepted " + cmd),
  };
}

test("oracle: a fresh explorer can complete every job, master every district and reopen the sanctuary", () => {
  const g = game(), {hero, do: play, deny} = g;
  function ready(site) {
    if (!hero().energy || hero().spent.includes(site)) play("rest fire");
  }
  // No seeded inventory, edits, gifts, or shop shortcuts.
  function supply(cost) {
    for (const [item, n] of Object.entries(cost)) {
      if (item === "coin" || item === "spark") continue;
      for (let i = 0; i < n && hero().bag[item] < n; i++) {
        if (V.recipes[item]) {
          supply(V.recipes[item][1]);
          play("make " + item);
          continue;
        }
        ready(item + "1");
        play("gather " + item + "1");
      }
    }
    assert.equal(V.shortfall(hero(), cost), "");
  }
  function build(id) {
    const tier = g.state.levels[id], cost = V.costOf(id, tier);
    supply(cost);
    const p = hero();
    play("build " + id);
    assert.equal(g.state.levels[id], tier + 1);
    assert.equal(hero().builds, p.builds + 1);
    assert.equal(hero().coin, p.coin - (cost.coin || 0));
    for (const k of Object.keys(V.goods)) assert.equal(hero().bag[k], p.bag[k] - (cost[k] || 0));
  }
  function finish(id, prize) {
    const [,, cost, reward] = V.jobs[id];
    supply(cost);
    const p = hero();
    play("talk " + id);
    assert.equal(hero().quests[id], 2);
    assert.equal(hero().coin, p.coin + reward);
    assert.equal(hero().xp, p.xp + 8);
    assert.equal(hero().bag[prize], p.bag[prize] + 1);
    deny("talk " + id);
  }
  function win(id) {
    ready(id);
    const p = hero(), boss = id === "warden";
    play("face " + id);
    assert.equal(hero().battle.charge, 3);
    assert.equal(hero().battle.hp, V.beasts[id][1] + (boss ? 3 * p.clears : 0));
    for (let turn = 0; hero().battle && turn < 24; turn++) {
      const b = hero().battle;
      assert.equal(b.turn, turn);
      play(V.intent(b) === "pounce" ? "move brace" : b.charge === 3 ? "move burst" : "move strike");
    }
    assert.equal(hero().battle, null);
    assert.equal(hero().wins, p.wins + 1);
    assert.equal(hero().clears, p.clears + Number(boss));
    assert.equal(hero().bag.spark, p.bag.spark + (boss ? 3 : 1));
    assert.equal(hero().coin, p.coin + (boss ? 24 : 4));
    deny("move strike");
  }
  function solve() {
    const code = V.routeCode(g.state.world, hero()).join("-");
    deny("face warden");
    deny("unlock " + code);
    for (let n = 1; n <= 4; n++) {
      for (const cmd of ["chest chest" + n, "read waystone" + n]) {
        play(cmd);
        deny(cmd);
      }
    }
    deny("unlock " + (code === "leaf-wave-sun" ? "sun-wave-leaf" : "leaf-wave-sun"));
    play("unlock " + code);
    deny("unlock " + code);
    deny("soothe warden");
    return code;
  }

  for (const cmd of ["rest fire","gather crystal1","bond owl","face boar","read waystone2",
    "chest chest3","face wisp","read waystone4","make axe","pet fox"]) deny(cmd);
  for (const id of ["mira","pip","orin"]) {
    play("talk " + id);
    assert.equal(hero().quests[id], 1);
    deny("talk " + id);
  }
  finish("mira","tea");
  finish("pip","pie");
  supply({herb:1});
  play("bond fox");
  deny("bond fox");
  ready("herb1");
  const herbs = hero().bag.herb;
  play("gather herb1");
  assert.equal(hero().bag.herb, herbs + 3);
  build("bridge");
  finish("orin","spark");
  supply({fish:1});
  play("bond owl");
  for (const pet of ["none","fox","owl"]) {
    play("pet " + pet);
    assert.equal(hero().pet, pet === "none" ? null : pet);
  }

  for (const id of ["garden","market","inn","workshop","tower","shrine"]) build(id);
  deny("make coat");
  build("workshop");
  for (const id of ["tea","lure","pie","axe","lens"]) {
    supply(V.recipes[id][1]);
    play("make " + id);
  }
  for (const id of ["slime","boar","wisp"]) {
    supply(V.beasts[id][3]);
    ready(id);
    const sparks = hero().bag.spark;
    play("soothe " + id);
    assert.equal(hero().bag.spark, sparks + 1);
    deny("face " + id);
    win(id);
  }
  supply(V.recipes.coat[1]);
  play("make coat");
  assert.deepEqual(hero().gear, ["axe","lens","coat"]);
  for (const id of hero().gear) deny("make " + id);
  const original = solve();
  win("warden");
  assert.equal(hero().clears, 1);
  assert.deepEqual(hero().found, []);
  assert.equal(hero(2).clears, 0);
  deny("face warden", 2);
  play("gather crystal3", 2); // district access is shared, personal seals are not

  for (const id of Object.keys(V.districts)) {
    for (let tier = g.state.levels[id]; tier < 3; tier++) build(id);
    deny("build " + id);
  }
  assert.equal(hero().builds, 21);
  ready("wood1");
  play("gather wood1");
  const before = hero();
  play("rest fire");
  assert.equal(hero().day, before.day + 1);
  assert.equal(hero().bag.herb, before.bag.herb + 3);
  assert.equal(hero().energy, V.stamina(hero(), g.state.levels));
  assert.equal(hero().hp, V.vitality(hero(), g.state.levels));
  for (const [item, count] of Object.entries({wood:5,stone:5,crystal:3,fish:3})) {
    const n = hero().bag[item];
    play("gather " + item + "1");
    assert.equal(hero().bag[item], n + count);
  }
  assert.notEqual(solve(), original);
  win("warden");
  assert.equal(hero().clears, 2);
  assert.equal(g.state.news.length, 10);
});

test("oracle: battle locks work and travel, but permits healing, retreat, defeat and recovery", () => {
  const g = game(), {hero, do: play, deny} = g;
  play("chest chest1");
  play("gather fish1");
  play("face slime");
  assert.equal(V.intent(hero().battle), "pounce");
  for (const cmd of ["move burst","use fish","rest fire","build garden","talk mira","gather herb1"]) deny(cmd);
  play("move strike");
  assert.equal(hero().hp, 6);
  play("use tea");
  assert.equal(hero().hp, 12);
  assert.equal(hero().bag.tea, 0);
  assert.equal(hero().battle.turn, 1);
  play("move flee");
  assert.equal(hero().battle, null);
  const pack = hero().bag;
  play("face slime");
  for (const move of ["strike","brace","brace","strike"]) play("move " + move);
  assert.equal(hero().hp, 1);
  assert.equal(hero().position, "fire");
  assert.equal(hero().battle, null);
  assert.deepEqual(hero().bag, pack);
  assert.equal(hero().wins, 0);
  play("use fish");
  assert.equal(hero().hp, 3);
  play("rest fire");
  assert.equal(hero().hp, 12);
  assert.deepEqual(hero().spent, []);
  play("face slime");
  play("move brace");
  assert.equal(hero().battle.charge, 3);
  assert.equal(hero().hp, 12);
  play("move burst");
  assert.equal(hero().wins, 1);
  assert.equal(V.level(hero()), 2);
  assert.equal(hero().hp, 14);
  assert.equal(hero().energy, 13);
});

function openStalls(g) {
  for (const cmd of ["gather wood1","gather wood2","gather stone1","build market"]) g.do(cmd);
  assert.equal(g.hero().bag.wood, 1);
}

test("oracle: gifts and escrow conserve every item and crown across three seats and stale purchases", () => {
  const g = game(), {hero, do: play, deny} = g;
  play("talk mira", 2);
  play("talk pip", 3);
  deny("offer wood 4", 1);
  openStalls(g);
  const totals = () => {
    const people = Object.values(g.state.players);
    return [people.reduce((n, p) => n + p.coin, 0),
      people.reduce((n, p) => n + p.bag.wood, 0) + g.state.lots.filter(l => l.item === "wood").length];
  };
  const start = totals();
  for (const cmd of ["gift 1 wood","gift 02 wood","gift 4 wood","gift 2 coin","gift 2 wood 2"]) deny(cmd);
  play("gift 2 wood");
  deny("gift 2 wood");
  assert.deepEqual(totals(), start);
  assert.equal(hero().help, 1);
  assert.equal(hero(2).bag.wood, 1);
  for (const price of ["0","-1","01","100","4 1"]) deny("offer wood " + price, 2);

  play("offer wood 99", 2);
  const first = g.state.rev;
  assert.equal(hero(2).bag.wood, 0);
  assert.deepEqual(totals(), start);
  deny("cancel " + first, 3);
  deny("take " + first, 3);
  deny("take " + first, 2);
  play("cancel " + first, 2);
  deny("cancel " + first, 2);
  assert.deepEqual(totals(), start);
  assert.equal(hero(2).bag.wood, 1);

  play("offer wood 4", 2);
  const lot = g.state.rev;
  assert.deepEqual(g.state.lots, [{id:lot, item:"wood", seller:2, price:4}]);
  for (const cmd of ["take " + first,"take 0" + lot,"take " + lot + " 1","cancel " + lot]) deny(cmd, 3);
  deny("take " + lot, 2);
  play("take " + lot, 3);
  deny("take " + lot, 1);
  deny("cancel " + lot, 2);
  assert.deepEqual([hero(2).coin,hero(3).coin,hero(2).bag.wood,hero(3).bag.wood], [10,2,0,1]);
  assert.deepEqual(totals(), start);
  assert.deepEqual(g.state.lots, []);
});

test("oracle: a full purse or backpack blocks a sale atomically but exact capacity works", () => {
  const g = game();
  openStalls(g);
  g.do("talk mira", 2);
  g.do("offer wood 2");
  const cmd = "take " + g.state.lots[0].id;
  const boundary = structuredClone(g.state);
  boundary.players[1].coin = 1e9 - 2;
  boundary.players[2].bag.wood = 9998;
  for (const full of ["seller","buyer"]) {
    const saved = structuredClone(boundary);
    if (full === "seller") saved.players[1].coin++;
    else saved.players[2].bag.wood++;
    assert.ok(V.validateVale(saved, 17));
    const prior = structuredClone(saved);
    assert.throws(() => V.actVale(saved, 2, cmd));
    assert.deepEqual(saved, prior);
  }
  const {state} = V.actVale(boundary, 2, cmd);
  assert.ok(V.validateVale(state, 17));
  assert.equal(state.players[1].coin, 1e9);
  assert.equal(state.players[2].bag.wood, 9999);
  assert.equal(state.players[2].coin, 4);
  assert.deepEqual(state.lots, []);
});

test("oracle: daily deliveries, stock limits and market discounts do not create repeatable free money", () => {
  const g = game(), {hero, do: play, deny} = g;
  assert.deepEqual(V.daily(17, hero()), {cost:{wood:2},coin:8});
  play("gather wood1");
  deny("gather wood1");
  play("gather wood2");
  play("contract pip");
  assert.equal(hero().coin, 14);
  assert.equal(hero().bag.wood, 2);
  deny("contract pip");
  play("rest fire");
  assert.deepEqual(V.daily(17, hero()), {cost:{stone:2},coin:10});
  play("gather stone1");
  play("contract pip");
  assert.equal(hero().contracts, 2);
  assert.equal(hero().coin, 24);
  assert.equal(hero().bag.stone, 0);
  deny("shop buy spark");
  play("shop buy wood", 2);
  assert.equal(hero(2).coin, 1);
  assert.equal(g.state.stock.wood, 7);
  deny("shop buy wood", 2);
  play("shop sell wood", 2);
  assert.equal(hero(2).coin, 2);
  assert.equal(hero(2).bag.wood, 0);
  assert.equal(g.state.stock.wood, 8);
  for (let i = 0; i < 16; i++) {
    play("gather wood1");
    play("shop sell wood");
    play("shop sell wood");
    play("rest fire");
  }
  assert.equal(g.state.stock.wood, 40);
  deny("shop sell wood");
  // A buy at stock N, followed by a sale at N-1, cannot pay for itself
  // with a surplus, even on a price step or at a fully upgraded bazaar.
  for (const item of Object.keys(V.goods)) for (let market = 0; market <= 3; market++) {
    for (let n = 1; n <= 40; n++) {
      const {buy} = V.price({[item]:n}, {market}, item);
      const {sell} = V.price({[item]:n-1}, {market}, item);
      assert.ok(buy >= sell && sell >= 1, item + " at stock " + n);
    }
  }
});

test("oracle: 512 public seats share 24 stalls without exposing other backpacks", () => {
  const g = game(64);
  openStalls(g);
  for (let seat = 2; seat <= 25; seat++) {
    g.do("gather wood1", seat);
    g.do("offer wood 1", seat);
    g.deny("offer wood 2", seat);
  }
  assert.equal(g.state.lots.length, 24);
  g.deny("offer wood 1");
  g.do("cancel " + g.state.lots[0].id, 2);
  g.do("offer wood 1");
  let state = g.state;
  for (let seat = 26; seat <= 512; seat++) state = V.actVale(state, seat, "talk mira").state;
  state = JSON.parse(JSON.stringify(state));
  assert.ok(V.validateVale(state, 64, 512));
  assert.equal(V.validateVale(state, 64, 511), false);
  assert.equal(V.validateVale(state, 64, 4), false);
  const view = V.projectVale(state, 512);
  assert.equal(view.me, 512);
  assert.equal(view.neighbors.length, 511);
  assert.equal(new Set(view.neighbors.map(p => p.id)).size, 511);
  for (const p of view.neighbors) {
    assert.notEqual(p.id, view.me);
    assert.deepEqual(Object.keys(p).sort(), ["builds","id","level","look","pet","position","request"]);
  }
  assert.equal("players" in view, false);
  assert.deepEqual(view.player, state.players[512]);
  assert.equal(view.lots.length, 24);
  assert.equal(Buffer.byteLength(JSON.stringify(view)) < 96 * 1024, true);
});

test("oracle: invalid commands, identities and corrupted saves are rejected without creating a player", () => {
  const g = game();
  for (const world of [0,65,1.5,"1",null]) assert.throws(() => V.createVale(world));
  for (const seat of [0,513,-1,1.5,"1",null]) {
    g.deny("talk mira", seat);
    assert.throws(() => V.projectVale(g.state, seat));
  }
  for (const cmd of [null,{},[],42,"","talk","talk mira 2","talk  mira","TALK MIRA",
    "talk mira\n","talk míra","talk constructor","gather wood0","build constructor",
    "gift 0 wood","shop buy constructor","make __proto__","move strike","x".repeat(81)]) g.deny(cmd);
  assert.deepEqual(g.state, V.createVale(17));
  for (const players of [0,1,false,true,"",null,[]]) {
    assert.equal(V.validateVale({...g.state,players}, 17), false);
  }
  openStalls(g);
  g.do("offer wood 2");
  g.do("face slime", 2);
  assert.ok(V.validateVale(g.state, 17, 2));
  assert.equal(V.validateVale(g.state, 16), false);
  assert.equal(V.validateVale(g.state, 17, 1), false);
  for (const mutate of [
    s => s.format++, s => s.rev = -1, s => s.levels.bridge = 4,
    s => s.stock.herb = 41, s => s.stock.spark = -1,
    s => s.players = [], s => s.players["01"] = s.players[1],
    s => s.players[1].day = 0, s => s.players[1].hp = 0, s => s.players[1].energy = -1,
    s => s.players[1].coin = 0.5, s => s.players[1].bag.wood = 10000,
    s => delete s.players[1].bag.herb, s => s.players[1].quests.pip = 3,
    s => s.players[1].spent.push("wood1"), s => s.players[1].found.push("elsewhere"),
    s => s.players[1].gear = ["axe","axe"], s => s.players[1].pet = "owl",
    s => s.players[2].battle.id = "mist", s => s.players[2].battle.charge = 4,
    s => s.lots[0].seller = 3, s => s.lots[0].price = 100, s => s.lots[0].id = s.rev + 1,
    s => s.lots.push({...s.lots[0], id:s.rev}), s => s.lots.push({...s.lots[0], seller:2}),
    s => s.news.push("x".repeat(181)),
  ]) {
    const copy = structuredClone(g.state);
    mutate(copy);
    assert.equal(V.validateVale(copy, 17), false, String(mutate));
  }
});

test("oracle: seeded mixed orders stay valid, bounded and deterministic after repeated cold loads", () => {
  const g = game(31);
  openStalls(g);
  for (let id = 2; id <= 6; id++) g.do("talk mira", id);
  const initial = g.state, accepted = [];
  let seed = 173;
  function pick(list) {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return list[Math.floor(seed * list.length / 4294967296)];
  }
  for (let i = 0; i < 800; i++) {
    const seat = pick([1,2,3,4,5,6]), p = g.hero(seat);
    const lot = g.state.lots[0]?.id || 1;
    const cmd = p.battle ? pick(["move brace","move strike","move burst","move flee","rest fire"]) :
      pick(["talk mira","talk pip","contract pip","gather wood1","gather wood2","gather stone1",
        "gather herb1","gather herb2","gather fish1","build workshop","build bridge","build garden",
        "face slime","soothe slime","bond fox","make tea","make lure","use tea","gift 2 herb",
        "gift 3 wood","shop buy wood","shop sell wood","offer wood 2","take " + lot,"cancel " + lot,
        "rest fire","rest fire","chest chest1","read waystone1","gather crystal1","gift 01 fish"]);
    if (!g.attempt(cmd, seat)) continue;
    accepted.push([seat,cmd]);
    const after = g.hero(seat);
    assert.ok(after.energy <= V.stamina(after, g.state.levels));
    assert.ok(after.hp <= V.vitality(after, g.state.levels));
    assert.ok(after.clears <= after.wins);
    assert.equal(new Set(g.state.lots.map(l => l.id)).size, g.state.lots.length);
  }
  assert.ok(accepted.length > 100 && accepted.length < 700);
  assert.equal(g.state.rev, initial.rev + accepted.length);
  const replay = accepted.reduce((s, [seat, cmd]) => V.actVale(s, seat, cmd).state, initial);
  assert.deepEqual(g.state, replay);
});
