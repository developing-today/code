// Run with node --test test/crew.test.mjs.
import assert from "node:assert/strict";
import {test} from "node:test";
import {calendar,invitation,localSlot,mergeReplies,openInvite,openSaved,proposal,rank,replyCode} from "../crew/model.mjs";

const base={
  id:"a".repeat(32), title:"遊び 🌙",dock:16,minutes:90,
  times:[Date.UTC(2032,2,18,23,30),Date.UTC(2032,2,19,23,30)],
};
const yes={name:"Ali",votes:[2,1]};
const no={name:"Lee",votes:[0,2]};

test("invite and save round trips preserve Unicode, times and guest separation",()=>{
  for (let n=1;n<=5;n++) for (let dock=0;dock<=64;dock++) {
    const call={...base,dock,times:Array.from({length:n},(_,i)=>base.times[0]+i*60000)};
    const guests=[{name:"Иван",votes:call.times.map((_,i)=>i%3)}];
    const hash=invitation(call);
    assert.match(hash,/^#crew1\.[a-zA-Z0-9_-]+$/);
    assert.deepEqual(openInvite(hash),call);
    assert.deepEqual(openSaved(JSON.stringify({call,guests})),{call,guests});
    assert.deepEqual(mergeReplies(call,[],replyCode(call,guests[0])).next,guests);
  }
});
test("an invalid or mismatched batch never mutates the original list",()=>{
  const original=[yes];
  const one=replyCode(base,no);
  for (const incompatible of [
    {...base,id:"b".repeat(32)}, {...base,title:"Another"},
    {...base,times:[...base.times].reverse()}, {...base,dock:1},{...base,minutes:60},
  ]) assert.throws(()=>mergeReplies(base,original,one+"\n"+replyCode(incompatible,yes)),/different invitation/);
  for (const raw of ["","x".repeat(41000),"rsvp1.**",one+"\ninvalid",Array(33).fill(one).join("\n")])
    assert.throws(()=>mergeReplies(base,original,raw));
  assert.deepEqual(original,[{name:"Ali",votes:[2,1]}]);
  const update={name:"ali",votes:[0,0]};
  const merged=mergeReplies(base,original,one+"\r\n"+replyCode(base,update));
  assert.deepEqual(merged,{next:[update,no],changed:["Ali"]});
  assert.deepEqual(mergeReplies(base,merged.next,one).next,merged.next);
  const full=Array.from({length:32},(_,i)=>({name:String(i),votes:[2,2]}));
  assert.throws(()=>mergeReplies(base,full,one),/32 guests/);
});

test("all pairs of two guests rank by Yes, then Maybe, then date",()=>{
  // Oracle gives each definite vote a weight greater than both possible maybes.
  for (let n=0;n<81;n++) {
    const digits=n.toString(3).padStart(4,"0").split("").map(Number);
    const guests=[{name:"a",votes:digits.slice(0,2)},{name:"b",votes:digits.slice(2)}];
    const score=i=>[0,1,3][digits[i]]+[0,1,3][digits[i+2]];
    const result=rank(base,guests);
    assert.equal(result[0].index,score(1)>score(0)?1:0);
    assert.deepEqual(result.map(r=>r.time).sort(),base.times);
  }
});
test("malformed dates, injected fields and oversized records fail closed",()=>{
  assert.equal(localSlot("2032-02-29T23:00"),new Date(2032,1,29,23).getTime());
  for (const s of ["2031-02-29T22:00","2032-04-31T12:00","2032-06-01T24:00","not a date"]) assert.throws(()=>localSlot(s));
  for (const patch of [
    {id:"abc"},{minutes:-1},{minutes:40},{dock:"2"},{dock:65},{dock:null},{dock:-1},
    {title:"\nBEGIN:VEVENT"},{title:"\u202ehello"},{title:"\u200d"},{times:[NaN]},
    {times:[...base.times,base.times[0]]},{times:[]},{times:[base.times[0]+1]},
    {url:"https://example.com"},{guests:[yes]},
  ]) assert.throws(()=>proposal({...base,...patch}));
  for (const patch of [{name:""},{name:"🐟".repeat(13)},{votes:[2]},{votes:[true,0]},{votes:[0,3]}])
    assert.throws(()=>replyCode(base,{...yes,...patch}));
  for (const input of ["#123","#crew1.%","#crew1."+ "A".repeat(2000),"#crew1._w"])
    assert.throws(()=>openInvite(input));
  for (const saved of ["{},","null",JSON.stringify({call:base,guests:[yes,yes]}),"x".repeat(16001)])
    assert.throws(()=>openSaved(saved));
});
test("calendar uses UTC across midnight, escapes text, folds UTF-8 and carries only the local dock URL",()=>{
  const title="Art, code; \\ "+ "🐚".repeat(20);
  const text=calendar({...base,title},0,"https://id.test",0);
  assert.ok(text.endsWith("END:VCALENDAR\r\n"));
  assert.ok(text.includes("DTSTAMP:19700101T000000Z\r\n"));
  assert.ok(text.includes("DTSTART:20320318T233000Z\r\nDTEND:20320319T010000Z"));
  assert.ok(text.includes("URL:https://id.test/try/haven/?dock=16\r\n"));
  assert.ok(text.replaceAll("\r\n ","").includes("SUMMARY:Art\\, code\\; \\\\ "+"🐚".repeat(20)));
  for (const line of text.split("\r\n")) assert.ok(Buffer.byteLength(line)<=75);
  assert.doesNotMatch(calendar({...base,dock:0},1,"https://id.test"),/URL:|LOCATION:/);
  assert.throws(()=>calendar(base,2,"https://id.test"));
});
