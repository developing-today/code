import test from "node:test";
import assert from "node:assert/strict";
import {encodeSave, decodeSave, maxBytes, stageCopy} from "../player/saves.mjs";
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
