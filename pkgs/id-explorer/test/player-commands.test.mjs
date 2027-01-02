import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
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

test("oracle: Apex Chrono named cabinet buttons use its advertised guest commands", () => {
  const game = readFileSync(new URL("../../id/apps/apex-chrono/game/Game.roc", import.meta.url), "utf8");
  const advertised = game.match(/"Buttons: (\[[^\\n]+)"/)?.[1];
  assert.ok(advertised, "Apex Chrono guest view declares its button command vocabulary");
  const expected = ["gas", "brake", "left", "right", "drift", "boost", "wait", "reset", "help"];
  assert.deepEqual([...advertised.matchAll(/\[([a-z]+)\]/g)].map(([, command]) => command), expected);

  const pad = commandPad("apex-chrono");
  assert.deepEqual(pad.keys.map(([command]) => command), expected);
  for (const [command, label] of pad.keys) {
    assert.ok(label, command + " has an accessible label");
    assert.deepEqual(commands("apex-chrono", command), [command]);
  }
  for (const [key, command] of [
    ["ArrowUp", "gas"], ["w", "gas"], ["ArrowDown", "brake"], ["s", "brake"],
    ["ArrowLeft", "left"], ["a", "left"], ["ArrowRight", "right"], ["d", "right"],
    [" ", "boost"], ["Enter", "boost"],
    ["[a", "gas"], ["[b", "brake"], ["[c", "right"], ["[d", "left"],
  ]) assert.deepEqual(commands("apex-chrono", key), [command], key);
  assert.deepEqual(commands("apex-chrono", "seed 137184"), ["seed 137184"]);
  assert.deepEqual(commands("apex-chrono", "commands"), ["help"]);
});

test("Bubble Keep's legend maps to distinct built-in Jump and Bubble actions", () => {
  const game = readFileSync(new URL("../../id/apps/bubble-keep/game/Game.roc", import.meta.url), "utf8");
  assert.ok(game.includes("[Left][Right][Jump][Bubble][P][?]"));
  const {keys} = commandPad("bubble-keep");
  assert.equal(new Set(keys.map(([key]) => key)).size, keys.length);
  for (const [token,label] of [["jump","Jump"],["bubble","Bubble"]]) {
    assert.deepEqual(keys.find(([,name]) => name === label), [token,label]);
    assert.deepEqual(commands("bubble-keep",token), [token]);
  }
  assert.deepEqual(commands("bubble-keep"," "), [" "]);
  assert.deepEqual(commands("bubble-keep","F"), ["F"]);
  assert.deepEqual(commands("bubble-keep","ArrowLeft"), ["left"]);
  assert.deepEqual(commands("bubble-keep","p"), ["p"]);
  assert.deepEqual(gamepadCommands("bubble-keep",padWith([0])), ["jump"]);
  assert.deepEqual(gamepadCommands("bubble-keep",padWith([1,2])), ["bubble"]);
  assert.deepEqual(gamepadCommands("bubble-keep",padWith([9])), ["p"]);
  const fire = gamepadEdges(undefined,padWith([1]),"bubble-keep");
  assert.deepEqual(fire.pressed, ["bubble"]);
  assert.deepEqual(gamepadEdges(fire.held,padWith([1]),"bubble-keep").pressed, []);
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
  axes: axes.length === 2 ? [...axes,0,0] : axes,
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
    assert.deepEqual(gamepadCommands("basalt-borough",padWith([button]),{worker:{depth:0,slot:0},width:2}),
      commands("basalt-borough",key,{worker:{depth:0,slot:0},width:2}),"borough button " + button);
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
      const mapped = {
        chip8: {0:"1", 2:"3", 3:"c", 4:"step", 5:"frame"},
        "cloud-cobbler": {3:"wait"},
        orbit: {3:"wave"},
      };
      assert.deepEqual(gamepadCommands(id, padWith([button]), { tick: 0 }),
        commands(id, mapped[id]?.[button] ?? token, { tick: 0 }), id + " button " + button);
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

test("oracle: CHIP-8 gamepad controls cover the full keyboard keypad and actions", () => {
  const keys = [
    [0,"1"],[1,"2"],[2,"3"],[3,"c"],[12,"4"],[13,"5"],[14,"6"],[15,"d"],
  ];
  for (const [button,key] of keys) {
    assert.deepEqual(gamepadCommands("chip8",padWith([button])),commands("chip8",key),"button "+button);
  }
  for (const [axes,key] of [
    [[0,-1,0,0],"7"],[[0,1,0,0],"8"],[[-1,0,0,0],"9"],[[1,0,0,0],"e"],
    [[0,0,0,-1],"a"],[[0,0,0,1],"0"],[[0,0,-1,0],"b"],[[0,0,1,0],"f"],
  ]) {
    assert.deepEqual(gamepadCommands("chip8",padWith([],axes)),commands("chip8",key),"axes "+axes);
  }
  for (const [button,key] of [[4,"step"],[5,"frame"],[6,"sample"],[9,"reset"]]) {
    assert.deepEqual(gamepadCommands("chip8",padWith([button])),commands("chip8",key),"button "+button);
  }
  const pad = commandPad("chip8");
  assert.equal(pad.layout,"chip8-debugger");
  assert.deepEqual(pad.toolbarKeys.map(([k])=>k),["step","frame","sample"]);
  assert.deepEqual(pad.keypadRows.map(row=>row.map(([,label])=>label)),[
    ["1","2","3","C"],
    ["4","5","6","D"],
    ["7","8","9","E"],
    ["A","0","B","F"],
  ]);
});

test("oracle: game-specific gamepad controls cover clear, wait, borough actions, and Orbit waves", () => {
  assert.deepEqual(gamepadCommands("cells",padWith([1])),commands("cells","c"));
  assert.deepEqual(gamepadCommands("cloud-cobbler",padWith([3])),commands("cloud-cobbler","w"));
  assert.deepEqual(gamepadCommands("orbit",padWith([3])),commands("orbit","n"));
  for (const [button,key] of [[1,"light"],[3,"harvest"],[4,"stair-01"],[5,"stair-12"],[6,"descend"],[9,"retry"]]) {
    assert.deepEqual(gamepadCommands("basalt-borough",padWith([button]),{worker:{depth:0,slot:0},width:2}),
      commands("basalt-borough",key,{worker:{depth:0,slot:0},width:2}),"button "+button);
  }
  for (const [button,key] of [[0,"step"],[2," "],[14,"left"],[12,"up"],[13,"down"],[15,"right"]]) {
    assert.deepEqual(gamepadCommands("basalt-borough",padWith([button]),{worker:{depth:0,slot:0},width:2}),
      commands("basalt-borough",key,{worker:{depth:0,slot:0},width:2}),"borough button "+button);
  }
});

test("oracle: Orbit direction plus fire is one gamepad edge and releases do not add a turn", () => {
  const first = gamepadEdges(undefined,padWith([0,14]),"orbit");
  assert.deepEqual(first.pressed,["left-fire"]);
  assert.deepEqual(gamepadCommands("orbit",padWith([0,14])),commands("orbit","left-fire"));
  for (const fire of [0,2,12]) {
    const releasedDirection = gamepadEdges(first.held,padWith([fire]),"orbit");
    assert.deepEqual(releasedDirection.pressed,[], "releasing direction must not fire again");
    assert.deepEqual(gamepadEdges(releasedDirection.held,padWith([fire]),"orbit").pressed,[]);
  }
  assert.deepEqual(gamepadCommands("orbit",padWith([14,15])),[]);
  assert.deepEqual(gamepadCommands("orbit",padWith([14,15,0])),commands("orbit","fire"));
  const stillHeld = gamepadEdges(first.held,padWith([14]),"orbit");
  assert.deepEqual(stillHeld.pressed,[]);
  const right = gamepadEdges(stillHeld.held,padWith([2,15]),"orbit");
  assert.deepEqual(right.pressed,["right-fire"]);
  assert.deepEqual(gamepadCommands("orbit",padWith([2,15])),commands("orbit","right-fire"));
});

test("Signal Circuit arrows and pad use guest commands and preserve typed placements", () => {
  const id = "signal-circuit";
  for (const [letter, direction] of [["w","Up"],["a","Left"],["s","Down"],["d","Right"]]) {
    for (const key of [letter, "Arrow"+direction, direction.toLowerCase()]) {
      assert.deepEqual(commands(id,key), [direction.toLowerCase()]);
    }
  }
  const keys = commandPad(id).keys.map(([key]) => key);
  assert.deepEqual(keys, ["up","left","down","right","wire","not","and","or","xor","rot","del","run"]);
  for (const key of [...keys, "put 3 2 NOT e", "truth"]) assert.deepEqual(commands(id,key), [key]);
});

for (const [id,actions,moves,primary] of [
  ["gravity-flip","left right flip wait",["flip","left","flip","right"],"flip"],
  ["mirror-vault","up left down right slash backslash rotate take test",["up","left","down","right"],"test"],
  ["hex-pulse","left right hold flip pulse",["flip","left","hold","right"],"hold"],
  ["well-plunge","left right fall jump shoot",["jump","left","fall","right"],"shoot"],
]) {
  test(id+" sends line commands for buttons, keyboard and standard controllers", () => {
    const {keys} = commandPad(id);
    assert.deepEqual(keys.map(([token]) => token),actions.split(" "));
    for (const [token,label] of keys) {
      assert.equal(label.toLowerCase(),token);
      assert.deepEqual(commands(id,token),[token]);
    }
    const button = index => gamepadCommands(id,{buttons:Array.from({length:16},(_,i)=>({pressed:i===index}))});
    for (const [i,arrow] of ["ArrowUp","ArrowLeft","ArrowDown","ArrowRight"].entries()) {
      assert.deepEqual(commands(id,arrow),[moves[i]]);
      assert.deepEqual(commands(id,"WASD"[i]),[moves[i]]);
      assert.deepEqual(button([12,14,13,15][i]),[moves[i]]);
    }
    assert.deepEqual(button(0),[primary]);
    for (const key of [" ","Enter"]) assert.deepEqual(commands(id,key),[primary]);
    for (const text of ["seed 137184","snapshot","restore Example:AbC","/","right 3"])
      assert.deepEqual(commands(id,text),[text]);
  });
}
