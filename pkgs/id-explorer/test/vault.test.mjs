import test from "node:test";
import assert from "node:assert/strict";
import {bindDrafts,draftShelf,indexVault,markdownFileName,matchesNote,readMarkdown} from "../player/vault.mjs";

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

function storage() {
  const entries = new Map();
  return {
    get length(){return entries.size;},
    key:i=>[...entries.keys()][i] ?? null,
    getItem:id=>entries.get(id) ?? null,
    setItem:(id,text)=>entries.set(id,text),
    removeItem:id=>entries.delete(id),
  };
}

test("unsaved notes reopen in their own scope, exactly, including duplicate titles",()=>{
  // Oracle: each draft is a separate record, with no text normalization.
  const db = storage();
  const local = draftShelf("local",()=>db);
  const other = draftShelf("local/second",()=>db);
  const notes = Array.from({length:160},(_,i)=>({
    name:["", "Morning", "Café", "__proto__"][i%4],
    content:"\n---\n[[notes]] ✓ ☀️ 📖\n"+i+"  ",
    base:null,
  }));
  for (const n of notes) assert.equal(local.write(n),true);
  assert.equal(other.write({name:"Different",content:"keep",base:null}),true);
  const recovered = draftShelf("local",()=>db).load();
  assert.equal(recovered.warning,"");
  const copies = bindDrafts(recovered.drafts,new Map());
  assert.equal(copies.size,notes.length);
  const projection = list=>list.map(({name,content})=>JSON.stringify([name,content])).sort();
  assert.deepEqual(projection([...copies.values()]),projection(notes));
  assert.equal(local.clear(),true);
  assert.deepEqual(local.load().drafts,[]);
  assert.equal(other.load().drafts[0].content,"keep");
});

test("only one recovered edit can attach to the exact original body",()=>{
  // Oracle: two versions that differ even by a single newline are distinct.
  const base = {name:"Plan",content:"Board train\n"};
  const first = {name:"Plan",content:"Arrive early",base};
  const second = {...first,content:"Walk to station"};
  for (const content of [base.content,base.content.trim(),"",undefined]) {
    const notes = content===undefined ? new Map() : new Map([["Plan",{name:"Plan",content}]]);
    const edits = bindDrafts([first,second],notes);
    assert.equal(edits.size,2);
    assert.deepEqual([...edits.values()],[first,second]);
    assert.equal(edits.get("Plan"),content===base.content?first:undefined);
    assert.equal(notes.get("Plan")?.content,content);
  }
});

test("another tab editing the same draft forks it without losing either revision",()=>{
  // Oracle: each tab sees both text versions after a concurrent edit.
  const db = storage();
  const a = draftShelf("local",()=>db), b = draftShelf("local",()=>db);
  const draft = {name:"Plan",content:"v1",base:null};
  a.write(draft);
  const stale = b.load().drafts[0];
  const newer = b.load().drafts[0];
  draft.content = "from A";
  a.write(draft);
  newer.content = "from B";
  b.write(newer);
  assert.equal(b.remove(stale),true);
  assert.deepEqual(a.load().drafts.map(d=>d.content).sort(),["from A","from B"]);
  assert.equal(a.remove(draft),true);
  assert.deepEqual(b.load().drafts.map(d=>d.content),["from B"]);
});

test("damaged entries and failed writes never replace another recoverable copy",()=>{
  // Oracle: unavailable storage preserves current text and last durable bytes.
  const db = storage(), shelf = draftShelf("test",()=>db);
  const draft = {name:"Read",content:"saved",base:null};
  assert.ok(shelf.write(draft));
  const broken = draft.id+"-broken";
  db.setItem(broken,"not json");
  db.setItem(broken+"-schema",JSON.stringify({name:5}));
  const recovered = shelf.load();
  assert.match(recovered.warning,/damaged/);
  assert.equal(recovered.drafts.length,1);
  db.setItem=()=>{throw new Error("full")};
  draft.content = "live edits";
  assert.equal(shelf.write(draft),false);
  assert.equal(draft.content,"live edits");
  assert.equal(shelf.load().drafts[0].content,"saved");
  assert.equal(db.getItem(broken),"not json");
  const blocked = draftShelf("test",()=>{throw new Error("unavailable")});
  assert.ok(blocked.load().warning);
  assert.equal(blocked.write(draft),false);
  assert.equal(blocked.clear(),false);
  assert.equal(blocked.remove(draft),false);
});

test("Markdown import preserves the original bytes and rejects binary files",async()=>{
  // Oracle: the input bytes round-trip even with a BOM, YAML and CRLFs.
  const original = "\ufeff---\r\nshelf: plans\r\n---\r\n☁️ [[Trip]]\n";
  const file = new File([original],"Field notes.MD");
  assert.deepEqual(await readMarkdown(file),{name:"Field notes",content:original});
  const text = new File([""],"no-extension");
  assert.deepEqual(await readMarkdown(text),{name:"no-extension",content:""});
  for (const bytes of [[0x00],[0xc3,0x28]]) {
    await assert.rejects(readMarkdown(new File([Uint8Array.from(bytes)],"bad.md")),/UTF-8/);
  }
  await assert.rejects(readMarkdown({size:512*1024+1}),/portable save limit/);
});
