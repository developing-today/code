// Oracle: reviewed Game.roc aliases, guest counters and presenter exceptions.
import test from "node:test";
import assert from "node:assert/strict";
import { compare, contract, effect } from "./action-parity.mjs";

const control = key => ({key,named:true,disabled:false});

test("Dockyard mode selection needs Launch and a two-player result", () => {
  const report = compare("dockyard-dash",{},"Buttons: [solo] [launch]",[control("solo"),control("reset")]);
  assert.deepEqual(report.findings,["missing:launch"]);
  assert.deepEqual(report.exceptions,["host:reset"]);
  assert.deepEqual(effect({mode:"solo"},{mode:"2p"}),["mode"]);
});

test("Castle reads both rows and suppresses only CPU keys", () => {
  const view = "| Buttons: [coil][brake] |\n| Buttons: [i][k] |\nTry [hint]";
  const app = "crank-castle";
  const controls = [control("w"),control("s")];
  assert.deepEqual(compare(app,{solo:false},view,controls).findings,["missing:i","missing:k"]);
  const cpu = compare(app,{solo:true},view,controls);
  assert.deepEqual(cpu.findings,[]);
  assert.deepEqual(cpu.exceptions,["cpu:i","cpu:k"]);
  assert.equal(contract(app,{},360).get("w"),"A Coil");
  assert.equal(contract(app,{},1280).get("w"),"WA Coil");
  assert.deepEqual(effect({hints:1,debt:0},{hints:1,debt:50}),["debt"]);
});

test("Drift distinguishes spent hints from inaccessible available hints", () => {
  const app = "drift-salvage";
  const hint = {...control("hint"),disabled:true};
  assert.deepEqual(compare(app,{hints:2},"Buttons: [hint]",[hint]).findings,["disabled:hint"]);
  assert.deepEqual(compare(app,{hints:3},"Buttons: [help]",[hint,control("help")]).exceptions,["spent:hint"]);
  assert.deepEqual(compare(app,{},"Buttons: [hint]",[{...control("hint"),named:false}]).findings,["name:hint"]);
});

test("Prose and unreviewed actions cannot create missing-control findings", () => {
  assert.deepEqual(compare("dockyard-dash",{},"Try Buttons: [launch]",[]),{unsupported:true});
  const row = compare("dockyard-dash",{},"Buttons: [internal]",[]);
  assert.deepEqual(row.unknown,["internal"]);
  assert.deepEqual(row.findings,[]);
});

test("Wildfire distinguishes the paid hint from Help and maps Level", () => {
  const report = compare("wildfire-spread",{},"Buttons: [Hint] [Level] [Help]",[control("v")]);
  assert.deepEqual(report.findings,["missing:Hint","missing:Help"]);
  assert.deepEqual(report.unknown,[]);
});
