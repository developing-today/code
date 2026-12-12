import test from "node:test";
import assert from "node:assert/strict";
import {indexVault,markdownFileName,matchesNote} from "../player/vault.mjs";

test("Roc determines which links count, including aliases and absent targets",()=>{
  // Oracle: the guest's directed edge list, never Markdown parsed by the UI.
  const records = {
    notes:[{name:"Plan",links:["A"]},{name:"A",links:["A","Later"]}],
    backlink_edges:[{from:"Plan",to:"A"},{from:"A",to:"A"},{from:"A",to:"Later"}]
  };
  const content = "---\ntitle: A\n---\n[[A|alias]] &#34; Café";
  const snapshot = {v:"OBS1",notes:[{name:"A",content:"[[Later]]"},{name:"Plan",content}]};
  const {notes,incoming} = indexVault(records,snapshot);
  assert.deepEqual([...incoming.get("A")],["Plan","A"]);
  assert.deepEqual([...incoming.get("Later")],["A"]);
  assert.equal(notes.has("Later"),false);
  assert.equal(notes.get("Plan").content,content);
  assert.ok(matchesNote(notes.get("Plan")," cafe\u0301 "));
  assert.ok(matchesNote(notes.get("Plan"),"plAN"));
  assert.equal(matchesNote(notes.get("Plan"),"later"),false);
  assert.equal(indexVault(records,{...snapshot,v:"other"}),null);
  assert.equal(indexVault(records,{...snapshot,notes:[]}),null);
});

test("a Markdown export is always one file with a bounded safe basename",()=>{
  // Oracle: preserve useful Unicode, remove path delimiters and controls.
  assert.equal(markdownFileName("Café ☕.md"),"Café ☕.md");
  assert.equal(markdownFileName(".."),"Untitled.md");
  for (const name of ["a/b","..\\notes","a\nb.md","🔷".repeat(800),"notes\u202Etxt.exe"]) {
    const file = markdownFileName(name);
    assert.match(file,/\.md$/);
    assert.doesNotMatch(file,/^[. ]|[\u0000-\u001f/\\\u202e]/);
    assert.ok(Buffer.byteLength(file)<=244);
  }
});
