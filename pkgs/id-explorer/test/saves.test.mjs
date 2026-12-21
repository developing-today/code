import test from "node:test";
import assert from "node:assert/strict";
import {encodeSave, decodeSave, maxBytes, stageCopy, recoverSaved, checkPrevious} from "../player/saves.mjs";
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
