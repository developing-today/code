import assert from "node:assert/strict";
import test from "node:test";
import { commandPad, commands } from "../player/commands.mjs";

const decode = (...args) => commands(...args).map(raw=>JSON.parse(raw));

test("oracle: all pad buttons deliver commands, raw guest JSON and unrelated games pass through", () => {
  for (const id of ["chip8","cells","cloud-cobbler","burrow","colony","orbit"]) {
    const {keys,hint} = commandPad(id);
    assert.ok(hint);
    assert.equal(new Set(keys.map(([key])=>key)).size,keys.length);
    for (const [key,label] of keys) {
      assert.ok(label);
      assert.ok(commands(id,key,{}).length,key);
    }
    const raw = '  {"kind":"Toggle","x":1,"y":2}';
    assert.deepEqual(commands(id,raw),[raw]);
    assert.deepEqual(commands(id,"Tab"),[]);
  }
  assert.equal(commandPad("chess"),null);
  assert.deepEqual(commands("chess","e2e4"),["e2e4"]);
});

test("oracle: Cloud Cobbler buttons and keyboard shortcuts each send one native action", () => {
  for (const [action,key] of [["stitch"," "],["east","ArrowRight"],["wait","W"],["reset","R"]]) {
    assert.deepEqual(commands("cloud-cobbler",action),[action]);
    assert.deepEqual(commands("cloud-cobbler",key),[action]);
  }
  assert.deepEqual(commands("cloud-cobbler","MoveEast"),["east"]);
  assert.deepEqual(commands("cloud-cobbler","ArrowLeft"),[]);
});

test("oracle: Cells uses the native text commands, including Space and Enter", () => {
  for (const key of [" ","Enter","step","S"]) assert.deepEqual(commands("cells",key),["step"]);
  assert.deepEqual(commands("cells","c"),["clear"]);
  assert.deepEqual(commands("cells","R"),["reset"]);
});

test("oracle: adjacent material needs a tool, an empty square needs a walk", () => {
  for (const [arrow,key,direction,x,y] of [
    ["ArrowUp","w","N",1,0],["ArrowDown","s","S",1,2],
    ["ArrowLeft","a","W",0,1],["ArrowRight","d","E",2,1],
  ]) {
    for (const [id,kind,person,tiles] of [
      ["burrow","Dig","digger","soil"],["colony","Mine","worker","ore_cells"],
    ]) {
      const records = {[person]:[1,1],[tiles]:[[x,y]]};
      assert.deepEqual(decode(id,arrow,records),[{kind,direction}]);
      assert.deepEqual(decode(id,key.toUpperCase(),records),[{kind,direction}]);
      assert.deepEqual(decode(id,key,{...records,[tiles]:[]}),[{kind:"Walk",direction}]);
      assert.deepEqual(decode(id,"walk-"+direction.toLowerCase(),records),[{kind:"Walk",direction}]);
    }
  }
  assert.deepEqual(decode("colony","Enter"),[{kind:"Deposit"}]);
  assert.deepEqual(decode("burrow","reset"),[{kind:"Reset"}]);
});

test("oracle: Orbit's QueueControls and Tick agree on the exact next turn", () => {
  for (const tick of [0,1,2,7,255,65535]) {
    const [order,advance] = decode("orbit","right-fire",{tick});
    assert.equal(order.kind,"QueueControls");
    assert.ok(order.id);
    assert.equal(order.for_tick,tick+1);
    assert.equal(order.steer,1);
    assert.equal(order.fire,true);
    assert.deepEqual(advance,{kind:"Tick",number:tick+1});
    assert.deepEqual(decode("orbit","ArrowLeft",{tick,pending:[order]}),[advance]);
    assert.deepEqual(decode("orbit","ArrowDown",{tick}),[advance]);
  }
  assert.equal(decode("orbit","a",{tick:0})[0].steer,-1);
  assert.deepEqual(decode("orbit","wave"),[{kind:"NewWave"}]);
});
