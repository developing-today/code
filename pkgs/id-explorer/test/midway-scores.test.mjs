import test from "node:test";
import assert from "node:assert/strict";
import { assignSeat, readBook, recordBest, standings, finalScores } from "../player/club/scores.mjs";

function record(id,fields,outcome="p1",score=999) {
  return {app_result:{app_id:id,players:["A","B"],outcome,result_kind:"match",score},...fields};
}
test("oracle: malformed browser data resets individual fields and cannot duplicate player slots",()=>{
  const fresh=readBook("");
  assert.deepEqual(readBook("{"),fresh);
  assert.deepEqual(readBook("null"),fresh);
  const b=readBook(JSON.stringify({
    order:[1,2,1,3], players:[{name:"  Kim   ",avatar:"new"}],
    tiles:"bogus",best:{"quarry-four/2":[0,-1,2.4,1000000001],"wrong":[]},
  }));
  assert.deepEqual(b.order,fresh.order);
  assert.deepEqual(b.players[0],{name:"Kim",avatar:"fox"});
  assert.equal(b.tiles,"dusk");
  assert.deepEqual(b.best,{"quarry-four/2":[0,null,null,null]});
  assignSeat(b,1,4);
  assignSeat(b,4,1);
  assert.deepEqual(b.order,fresh.order);
});

test("oracle: seat rotation and save reload preserve independent human maxima by game and difficulty",()=>{
  const id="quarry-four";
  let b=readBook(null);
  const model=new Map();
  let seed=15;
  const next=n=>((seed=Math.imul(1664525,seed)+1013904223>>>0)>>>6)%n;
  for (let i=0;i<3000;i++) {
    const humans=1+next(4), difficulty=1+next(3);
    assignSeat(b,next(4),next(4));
    assert.equal(new Set(b.order).size,4);
    const r=record(id,{humans,difficulty,p1:next(31),p2:next(31),p3:next(31),p4:next(31)});
    for(let seat=0;seat<humans;seat++) {
      const key=difficulty+"/"+b.order[seat];
      model.set(key,Math.max(model.get(key)??-1,r["p"+(seat+1)]));
    }
    recordBest(b,id,r);
    assert.equal(recordBest(b,id,r),false);
    if (i%50===0) b=readBook(JSON.stringify(b));
    const rows=standings(b,id,difficulty);
    for (let player=0;player<4;player++) {
      const row=rows.find(r=>r.i===player);
      assert.equal(row?.score,model.get(difficulty+"/"+player));
      if (row) assert.equal(row.rank,1+rows.filter(r=>r.score>row.score).length);
    }
    assert.deepEqual(standings(b,"another",difficulty),[]);
  }
});

test("oracle: only terminal human totals qualify, including a zero or a shared win",()=>{
  const f=(id,fields,outcome,score)=>finalScores(id,record(id,fields,outcome,score));
  assert.deepEqual(f("euchre-table",{humans:1,p1:0,p2:10},"p2",10),[0]);
  assert.deepEqual(f("euchre-table",{humans:1,p1:0},"in_progress"),[]);
  assert.deepEqual(f("euchre-table",{humans:2,p1:1}),[]);
  assert.deepEqual(f("pig-picnic",{p1:13,p2:30}),[13,30]);
  assert.deepEqual(f("crank-castle",{},"won",10),[10,10]);
  assert.deepEqual(f("loomdeep",{mode:"Arena",moss:{score:3},iris:{score:7,owner:"2"}}),[3,7]);
  assert.deepEqual(f("morris-mill",{},"B",null),[0,2]);
  assert.deepEqual(f("crown-crossing",{},"draw",null),[1,1]);
  assert.deepEqual(f("honey-run",{},"harvested",136),[136]);
  assert.deepEqual(finalScores("wrong",record("quarry-four",{})),[]);
});

test("Pacifism personal bests keep distinct score cohorts",()=>{
  const book=readBook(null);
  const run=(walls,curve,mode,score)=>({phase:"lost",mode,initial:{walls,curve},
    app_result:{app_id:"pacifism",outcome:"game_over",result_kind:"score",score}});
  assert.equal(recordBest(book,"pacifism",run("classic","ramp-v1","pacifism",50)),true);
  assert.equal(recordBest(book,"pacifism",run("safe","ramp-v1","pacifism",80)),true);
  assert.equal(recordBest(book,"pacifism",run("classic",undefined,"pacifism",30)),true);
  assert.equal(recordBest(book,"pacifism",run("classic","ramp-v1","shepard",40)),true);
  assert.equal(recordBest(book,"pacifism",run("classic","future","pacifism",999)),false);
  assert.equal(recordBest(book,"pacifism",{...run("classic","ramp-v1","pacifism",999),phase:"playing"}),false);
  const restored=readBook(JSON.stringify(book));
  for (const [cohort,score] of [[21,50],[22,80],[23,30],[25,40]])
    assert.deepEqual(standings(restored,"pacifism",cohort).map(r=>r.score),[score]);
  for (const cohort of [2,24,26,27,28]) assert.deepEqual(standings(restored,"pacifism",cohort),[]);
});
