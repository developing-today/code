import assert from "node:assert/strict";
import test from "node:test";
import { roomDrafts } from "../community/drafts.mjs";

function storage() {
  const data = new Map();
  return {
    get length() { return data.size; },
    key: i => [...data.keys()][i] ?? null,
    getItem: key => data.get(key) ?? null,
    setItem: (key,value) => data.set(key,value),
    removeItem: key => data.delete(key),
  };
}
const reply = "content/raw-blake3-256." + "a".repeat(64);

test("reload restores the active reply, delivery identity and parked topic separately", () => {
  const disk = storage(), tab = storage();
  const open = () => roomDrafts("alice","garden",true,()=>disk,()=>tab);
  const drafts = open();
  drafts.write(null,"First post","Garden notes");
  drafts.select(reply);
  drafts.write(reply,"Hello","Not inherited","abcde12345_-");
  const restored = open();
  assert.equal(restored.active(),reply);
  assert.deepEqual(restored.read(reply),{text:"Hello",title:"",saved:true,nonce:"abcde12345_-"});
  restored.write(reply,"","");
  restored.select();
  assert.equal(open().active(),undefined);
  assert.equal(open().read(reply),undefined);
  assert.equal(open().read().title,"Garden notes");
  assert.equal(open().read().text,"First post");
});

test("account change clears the current room and preserves other accounts, rooms and apps", () => {
  const disk = storage(), tab = storage();
  const open = (user,room,forum=true) => roomDrafts(user,room,forum,()=>disk,()=>tab);
  const drafts = open("alice","garden");
  drafts.write(null,"Topic","Title");
  drafts.write(reply,"Reply","");
  drafts.select(reply);
  const others = [open("alice","art"),open("bob","garden"),open("alice","garden",false)];
  for (const other of others) {
    assert.equal(other.active(),undefined);
    assert.equal(other.read(),undefined);
    assert.equal(other.read(reply),undefined);
    other.write(null,"Other draft","");
  }
  assert.equal(open("alice","garden").clear(),true);
  assert.equal(open("alice","garden").read(),undefined);
  assert.equal(open("alice","garden").read(reply),undefined);
  assert.equal(open("alice","garden").active(),undefined);
  for (const other of others) assert.equal(other.read().text,"Other draft");
});

test("a stale tab cannot clear a newer draft when its post succeeds", () => {
  const disk = storage();
  const open = () => roomDrafts("alice","garden",false,()=>disk);
  const first = open(), second = open();
  first.write(null,"Posting","","abcde12345_-");
  assert.equal(second.read().text,"Posting");
  second.write(null,"New draft","");
  assert.match(first.write(null,"",""),/another tab/);
  assert.equal(open().read().text,"New draft");
});

test("malformed saved values are ignored and unavailable storage retains live edits", () => {
  const disk = storage();
  const open = () => roomDrafts("alice","garden",true,()=>disk);
  open().write(null,"Body","Title");
  const key = disk.key(0);
  for (const raw of ["{", '{"title":"Title","text":"Body","nonce":10}', '{"text":"Body","title":[]}', "null"]) {
    disk.setItem(key,raw);
    assert.equal(open().read(),undefined);
  }
  const blocked = () => { throw new Error("Storage disabled"); };
  const drafts = roomDrafts("alice","garden",false,blocked,blocked);
  assert.match(drafts.write(reply,"Hello",""),/only in this tab/);
  assert.equal(drafts.read(reply).text,"Hello");
  assert.equal(drafts.read(reply).saved,false);
  assert.equal(drafts.clear(),true);
  assert.equal(drafts.read(reply),undefined);
});

test("image drafts remember the requirement and category but never the file or its name", () => {
  const disk = storage(), tab = storage();
  const open = target => roomDrafts("alice",["links",target],true,()=>disk,()=>tab);
  const draft = open("first");
  const imageHash="9".repeat(64);
  draft.write(null,"Photo","Topic","abcde12345_-",{
    category:"garden",needsImage:true,imageHash,file:{name:"private.png"},imageData:"secret pixels",
  });
  assert.doesNotMatch(disk.getItem(disk.key(0)),/private|secret|png/);
  assert.equal(open("second").read(),undefined);
  const restored = open("first");
  assert.deepEqual(restored.read(),{
    text:"Photo",title:"Topic",nonce:"abcde12345_-",saved:true,category:"garden",needsImage:true,imageHash,
  });
  restored.write(null,"","");
  assert.equal(open("first").read(),undefined);
});
