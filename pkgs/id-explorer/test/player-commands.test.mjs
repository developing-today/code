import assert from "node:assert/strict";
import test from "node:test";
import { commandPad, commands, gamepadCommands, gamepadEdges, gamepadTokens } from "../player/commands.mjs";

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

test("oracle: Cells uses the native text commands, including Space and Enter", () => {
  for (const key of [" ","Enter","step","S"]) assert.deepEqual(commands("cells",key),["step"]);
  assert.deepEqual(commands("cells","c"),["clear"]);
  assert.deepEqual(commands("cells","R"),["reset"]);
});

test("oracle: Cloud Cobbler maps one gesture to one native text command", () => {
  for (const [command,keys] of [
    ["stitch",["s"," "]], ["east",["MoveEast","ArrowRight","D"]], ["wait",["W"]], ["reset",["R"]],
  ]) {
    for (const key of [command,...keys]) assert.deepEqual(commands("cloud-cobbler",key),[command]);
  }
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

test("oracle: map and sketch examples produce guest events without rewriting IDs or JSON", () => {
  const map = {nodes:[{id:"R"}]};
  const decodeMap = text=>decode("mind-map",text,map);
  assert.deepEqual(decodeMap("add Trip R Plan a trip"),[{kind:"AddNode",id:"Trip",parent:"R",name:"Plan a trip",x:1,y:2}]);
  assert.deepEqual(decodeMap("link Trip R"),[{kind:"AddCrossLink",source:"Trip",target:"R"}]);
  assert.deepEqual(decodeMap("rename Trip Café stops"),[{kind:"Rename",id:"Trip",name:"Café stops"}]);
  assert.deepEqual(decodeMap("reparent Trip Q"),[{kind:"Reparent",id:"Trip",new_parent:"Q"}]);
  assert.deepEqual(decode("sketch","rect Box 20 -30"),[{kind:"AddShape",shape:"rect",id:"Box",x:20,y:-30,x2:40,y2:-20,label:""}]);
  assert.deepEqual(decode("sketch","text A 0 0 West Wing")[0].label,"West Wing");
  assert.deepEqual(decode("sketch","copy B A"),[{kind:"CopyOwnStroke",id:"B",copy_of:"A"}]);
  assert.deepEqual(decode("sketch","undo B"),[{kind:"UndoOwnStroke",id:"B"}]);
  for (const text of ["undo a b","copy a","rect a 1","rect a 0x2 4","text x 1e4 0","line a 9007199254740991 2"])
    assert.deepEqual(commands("sketch",text),[],text);
  for (const text of ["link A","add A B","rename","reparent A B C"])
    assert.deepEqual(decodeMap(text),[],text);
  for (const id of ["mind-map","sketch"]) {
    const raw = ' {"kind":"Custom"}';
    assert.deepEqual(commands(id,raw),[raw]);
  }
});

const padWith = (pressed = [], axes = [0, 0]) => ({
  buttons: Array.from({ length: 17 }, (_, i) => ({ pressed: pressed.includes(i) })),
  axes,
});

test("oracle: gamepad D-pad and left stick produce the keyboard arrows' commands", () => {
  for (const [button, stick, key] of [
    [12, [0, -1], "ArrowUp"], [13, [0, 1], "ArrowDown"],
    [14, [-1, 0], "ArrowLeft"], [15, [1, 0], "ArrowRight"],
  ]) {
    assert.deepEqual(gamepadTokens(padWith([button])), [key.toLowerCase()]);
    assert.deepEqual(gamepadTokens(padWith([], stick)), [key.toLowerCase()]);
    for (const id of ["burrow", "colony", "orbit", "cloud-cobbler"]) {
      assert.deepEqual(gamepadCommands(id, padWith([button]), { tick: 0 }),
        commands(id, key, { tick: 0 }), id + " button " + button);
      assert.deepEqual(gamepadCommands(id, padWith([], stick), { tick: 0 }),
        commands(id, key, { tick: 0 }), id + " stick " + key);
    }
  }
  // Inside the deadzone the stick is silent, and a missing pad is silent.
  assert.deepEqual(gamepadTokens(padWith([], [0.49, -0.49])), []);
  assert.deepEqual(gamepadTokens(null), []);
  assert.deepEqual(gamepadCommands("cells", null), []);
});

test("oracle: gamepad face and shoulder buttons dispatch the same commands as their keys", () => {
  for (const [button, token] of [[0, "enter"], [2, " "], [3, "step"], [9, "reset"], [4, "undo"], [5, "next"]]) {
    assert.deepEqual(gamepadTokens(padWith([button])), [token]);
    for (const id of ["chip8", "cells", "cloud-cobbler", "burrow", "colony", "orbit"]) {
      assert.deepEqual(gamepadCommands(id, padWith([button]), { tick: 0 }),
        commands(id, token, { tick: 0 }), id + " button " + button);
    }
  }
  assert.deepEqual(gamepadCommands("cells", padWith([0])), ["step"]);
  assert.deepEqual(gamepadCommands("cells", padWith([9])), ["reset"]);
  assert.deepEqual(gamepadCommands("cloud-cobbler", padWith([4])), ["undo"]);
  assert.deepEqual(gamepadCommands("cloud-cobbler", padWith([5])), ["next"]);
  assert.deepEqual(decode("colony", "Enter"), gamepadCommands("colony", padWith([0])).map(raw => JSON.parse(raw)));
});

test("oracle: gamepad edges fire once per press, not per poll", () => {
  const first = gamepadEdges(undefined, padWith([15]));
  assert.deepEqual(first.pressed, ["arrowright"]);
  const stillHeld = gamepadEdges(first.held, padWith([15]));
  assert.deepEqual(stillHeld.pressed, []);
  const released = gamepadEdges(stillHeld.held, padWith([]));
  assert.deepEqual(released.pressed, []);
  const repressed = gamepadEdges(released.held, padWith([15, 0]));
  assert.deepEqual(repressed.pressed, ["enter", "arrowright"]);
});
