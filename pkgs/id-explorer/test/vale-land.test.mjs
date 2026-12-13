// Usage: node --test test/vale-land.test.mjs
// Oracle: an independent flood fill from the plaza reaches at least one
// side of each enabled landmark, and no side of each locked landmark.
import assert from "node:assert/strict";
import { test } from "node:test";
import { land, place, spots } from "../realms/vale-land.mjs";

const plaza = {x:15,y:22};
const byGate = {
  open: "plot1 plot2 plot3 plot4 plot5 plot6 fire mira pip orin market workshop garden inn tower shrine bridge wood1 wood2 wood3 stone1 stone2 herb1 herb2 fish1 fox slime chest1 waystone1",
  bridge: "wood4 fish2 stone3 herb3 crystal1 crystal2 owl boar chest2 waystone2",
  tower: "crystal3 crystal4 herb4 fish3 wisp chest3 waystone3",
  shrine: "warden chest4 waystone4",
};
const expected = Object.entries(byGate).flatMap(([gate, ids]) => ids.split(" ").map(id => ({gate,id})));

function view(world, mask, position = "") {
  return {
    world, me:1, player:{position, pet:null, spent:[], found:[], tamed:[]}, neighbors:[],
    levels:{bridge:mask & 1, tower:(mask>>1)&1, shrine:(mask>>2)&1,
      market:world%4, inn:(world+1)%4, garden:(world+2)%4, workshop:(world+3)%4},
  };
}

function explore(map) {
  const {width:w, height:h, ground, objects} = map;
  const cells = new Uint8Array(w*h);
  const at = (x,y) => x + y*w;
  for (const object of objects) {
    if (object.blocking !== false) cells[at(object.x, object.y)] = 2;
  }
  const work = [[plaza.x,plaza.y]];
  let n = 0;
  while (n < work.length) {
    const [x,y] = work[n++];
    if (x<0 || y<0 || x>=w || y>=h || cells[at(x,y)]) continue;
    if (ground[y][x] === "water" || ground[y][x] === "rock") continue;
    cells[at(x,y)] = 1;
    work.push([x-1,y],[x+1,y],[x,y-1],[x,y+1]);
  }
  return (x,y) => cells[at(x,y)] === 1;
}
const canTalk = (reached, {x,y}) => reached(x-1,y) || reached(x+1,y) || reached(x,y-1) || reached(x,y+1);

test("All 64 seeds obey the eight combinations of district gates", () => {
  assert.deepEqual([...spots].sort(),expected.map(({id})=>id).sort());
  assert.equal(place("other"),undefined);
  assert.equal(place("__proto__"),undefined);
  for (let world=1;world<=64;world++) {
    for (let mask=0;mask<8;mask++) {
      const frame = view(world,mask);
      const map = land(frame);
      const reached = explore(map);
      const actual = new Map(map.objects.map(o=>[o.id,o]));
      const position = new Set(map.objects.map(o=>o.x + "," + o.y));
      assert.equal(actual.size,map.objects.length,"unique visual IDs");
      assert.equal(position.size,map.objects.length,"distinct tiles");
      assert.deepEqual(map.spawn,plaza);
      for (const x of [14,15,16]) assert.ok(reached(x,22),"room for the first step");
      assert.equal(map.objects.filter(o=>o.interactive!==false).length, expected.length);
      for (const {gate,id} of expected) {
        const item = actual.get(id);
        const address = place(id);
        assert.equal(item.label,address.name);
        assert.equal(item.x,address.x);
        assert.equal(item.y,address.y);
        assert.equal(address.needs ?? "open",gate);
        const available = gate==="open" || !!frame.levels[gate];
        assert.equal(canTalk(reached,item),available,"realm "+world+" gates "+mask+" at "+id);
      }
    }
  }
});

test("Reload lands by the last accessible landmark and hands off to the next keeper", () => {
  const unlocked = explore(land(view(17,7)));
  for (const {id,gate} of expected) {
    const {spawn} = land(view(17,7,id));
    const {x,y} = place(id);
    assert.equal(Math.abs(x-spawn.x)+Math.abs(y-spawn.y),1,id);
    assert.ok(unlocked(spawn.x,spawn.y),id);
    if (gate!=="open") assert.deepEqual(land(view(17,0,id)).spawn,plaza);
  }
  assert.deepEqual(land(view(17,0,"gone")).spawn,plaza);
});

test("Repeated visits retain their scenery and do not mutate the player record", () => {
  const state = view(37,7,"mira");
  state.player = {...state.player, pet:"fox", spent:["wood1"], found:["chest2"], tamed:["fox"]};
  state.neighbors = [{id:1,position:"mira"},{id:2,position:"pip"},{id:3,position:"owl"}];
  const untouched = structuredClone(state);
  const first = land(state);
  assert.deepEqual(land(state),first);
  assert.notDeepEqual(land({...state,world:38}).ground, first.ground);
  assert.deepEqual(state,untouched);
  assert.equal(first.pet,"fox");
  const find = id => first.objects.find(o=>o.id===id);
  assert.ok(find("wood1").asleep && find("chest2").asleep && find("fox").tamed);
  assert.equal(find("peer1"),undefined);
  const reached = explore(first);
  for (const id of ["peer2","peer3"]) {
    const peer = find(id);
    assert.equal(peer.blocking,false);
    assert.ok(reached(peer.x,peer.y));
  }
  const other = land({...state, neighbors:[]});
  assert.deepEqual(first.objects.filter(o=>o.kind!=="peer"),other.objects);
  assert.deepEqual(first.ground,other.ground);
  assert.deepEqual(first.spawn,other.spawn);
});

test("The warden wakes at the seal and a live encounter keeps creatures alert", () => {
  const state = view(1,7);
  const sleeping = id => land(state).objects.find(o=>o.id===id).asleep;
  assert.ok(sleeping("warden"));
  state.player.found = ["warden"];
  assert.ok(!sleeping("warden"));
  state.player.spent = ["warden","slime"];
  state.player.battle = {id:"warden"};
  assert.ok(!sleeping("warden") && sleeping("slime"));
  state.player.battle = null;
  assert.ok(sleeping("warden"));
});
