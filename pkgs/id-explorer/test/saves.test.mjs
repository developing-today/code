import test from "node:test";
import assert from "node:assert/strict";
import {encodeSave, decodeSave, maxBytes, stageChip8Activity, stageResistorActivity, stageCopy, recoverSaved, checkPrevious} from "../player/saves.mjs";
const meta = {id:"checklist", version:"1.0.0"};
const sample = JSON.stringify({tasks:[{text:"Call Jo 🐘"}]});

test("a save belongs to one app and version, with a checksum over the exact snapshot",async()=>{
  const text = await encodeSave(meta,sample);
  assert.equal(await decodeSave(meta,text),sample);
  await assert.rejects(decodeSave(meta,text.replace("Jo","Ed")),/damaged/);
  await assert.rejects(decodeSave({...meta,version:"2"},text),/version/);
  await assert.rejects(decodeSave({...meta,id:"irc"},text),/belongs to checklist/);
  await assert.rejects(decodeSave(meta,text.slice(1)),/Choose/);
  await assert.rejects(encodeSave({id:"timers"},sample),/cannot save/);
});

test("bound UTF-8 size, shape and nesting of local files",async()=>{
  await assert.rejects(decodeSave(meta,"a".repeat(maxBytes+1)),/512/);
  await assert.rejects(encodeSave(meta,JSON.stringify({title:"🐘".repeat(maxBytes/3)})),/512/);
  await assert.rejects(encodeSave(meta,'{"a":'+"[".repeat(40)+"]".repeat(40)+"}"),/nested/);
  for (const s of ["", "null", "[]", "3"]) await assert.rejects(encodeSave(meta,s),/read/);
});

test("an app silently resetting to defaults cannot replace the current session",async()=>{
  const fresh = {restore(){},snapshot:()=>"{}",view:()=>"Tasks"};
  await assert.rejects(stageCopy(sample,async()=>fresh),/exact copy/);
  fresh.restore = data=>{fresh.snapshot=()=>data;};
  assert.equal(await stageCopy(sample,async()=>fresh),fresh);
  fresh.view = ()=>"";
  await assert.rejects(stageCopy(sample,async()=>fresh),/exact copy/);
});

test("oracle: stored recovery preserves every UTF-8 byte, including whitespace and incompatible versions",async()=>{
  const old = await encodeSave({...meta, version:"0.9.9"},sample);
  for (const text of [old, old + "\n", "🍁 unreadable", " ".repeat(maxBytes), "\uFEFF" + old]) {
    const file = recoverSaved(meta, text);
    assert.equal(file.name, "checklist.saved.id-save.json");
    assert.deepEqual(Buffer.from(await file.arrayBuffer()),Buffer.from(text));
  }
  assert.throws(()=>recoverSaved(meta, null),/no saved/);
  assert.throws(()=>recoverSaved(meta, "\ud800"),/UTF-8/);
  assert.throws(()=>recoverSaved(meta, "x".repeat(maxBytes+1)),/512/);
});

test("oracle: replacement requires a fresh exact restore of the previous copy",async()=>{
  const text = await encodeSave(meta, sample);
  const guest = async()=>({restore(){}, view:()=>"Tasks", snapshot:()=>sample});
  const reset = async()=>({restore(){},view:()=>"Tasks",snapshot:()=>"{}"});
  const denied = /cannot reopen the saved copy/;
  await checkPrevious(meta, null, reset);
  await checkPrevious(meta, text, guest);
  await assert.rejects(checkPrevious(meta, text, reset),denied);
  await assert.rejects(checkPrevious(meta, text.replace("Jo","Ed"),guest),denied);
  await assert.rejects(checkPrevious({...meta, version:"2.0.0"}, text, guest),denied);
  await assert.rejects(checkPrevious({...meta, id:"irc"}, text, guest),denied);
});

// A v1 save's RNG is stored as decimal text. Comparing via JavaScript
// Number would change this exact historical value.
test("CHIP-8 permits only an exact v1 byte projection of the v2 guest state",async()=>{
  const legacy='{"v_ver":1,"mem":"f00a1202","rng":18446744073709551614,"demo":0}';
  const canonical='{"v_ver":2,"mem":"f00a1202","rng":18446744073709551614,"demo":0,"cart_id":"","cart_digest":"","cart_profile":"chip8","cart_rom":"","cart_seed":18446744073709551614,"running":false,"tickrate":10}';
  const make=snapshot=>async()=>({restore(){},snapshot:()=>snapshot,view:()=>"CHIP-8"});
  assert.equal((await stageChip8Activity(legacy,make(canonical))).snapshot(),canonical);
  assert.equal((await stageChip8Activity(canonical,make(canonical))).snapshot(),canonical);
  for (const change of [
    s=>s.replace("f00a1202","f00a1201"),
    s=>s.replace('"cart_seed":18446744073709551614','"cart_seed":18446744073709551615'),
    s=>s.replace('"rng":18446744073709551614','"rng":18446744073709551615'),
    s=>s.replace('"running":false','"running":true'),
    s=>s.replace('"tickrate":10','"tickrate":9'),
  ]) await assert.rejects(stageChip8Activity(legacy,make(change(canonical))),/exact copy/);
  await assert.rejects(stageChip8Activity(legacy.replace('"v_ver":1','"v_ver":3'),make(canonical)),/exact copy/);
});

test("Resistor projection allows only a canonical old decode or exact old round", async()=>{
  const bands="bands4 red red red gold";
  const old="challenge-state 3 1 0 3 0 1 1 "+bands;
  const projected="challenge-state 3 1 0 3 0 1 1 0 1 0 "+bands;
  const withStatus = body => body+"\n#status 1 Restored.";
  const fixture = result => async () => ({ restore(){}, snapshot:()=>result, view:()=>"Resistance" });
  assert.equal((await stageResistorActivity(bands,fixture(withStatus(bands)))).legacyCommand,bands);
  assert.equal((await stageResistorActivity(old,fixture(withStatus(projected)))).legacyCommand,"");
  assert.equal((await stageResistorActivity(withStatus(projected),fixture(withStatus(projected)))).legacyCommand,"");
  for(const [before,after] of [
    [old,withStatus(projected.replace(" 0 1 0 "," 0 0 0 "))],
    [old,withStatus(projected.replace(" 3 1 0 3 "," 3 1 1 3 "))],
    [bands,withStatus("bands4 red red orange gold")],
    [bands,withStatus(bands)+"\n#status 1 Extra"],
    [bands,withStatus(bands)+"\n"],
    [bands,withStatus(bands).replace("#status 1","#status 0")],
    ["encode 2200",withStatus(bands)], ["garbage",withStatus(bands)],
    [bands+"\n",withStatus(bands)],
  ]) await assert.rejects(stageResistorActivity(before,fixture(after)),/exact copy/);
});
