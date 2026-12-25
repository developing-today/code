import assert from "node:assert/strict";
import test from "node:test";
import { catalogDb } from "./catalog-db.mjs";
import { leagueResponse } from "../src/league.mjs";
import { resultsFor, remember, ranked, publicResult } from "../reach/surf-records.mjs";

const finish = {runId:"boat",attempt:1,level:2,stage:3,lap:0,status:"won",stageScore:910,
  score:3130,stageFrames:520,runFrames:1500,practice:false,control:"touch"};
const board = {level:2,stage:0,lap:0,control:"all",sort:"best"};
test("oracle: cumulative and bay records, retry exclusion, durable independent records, no replay uploaded",()=>{
  const [full,bay] = resultsFor(finish);
  assert.deepEqual([full.stage,full.score,full.frames],[0,3130,1500]);
  assert.deepEqual([bay.stage,bay.score,bay.frames],[3,910,520]);
  assert.deepEqual(publicResult(full),{action:"result",score:3130,frames:1500,control:"touch"});
  let rows=remember([],resultsFor(finish));
  rows=remember(rows,resultsFor(finish));
  assert.equal(rows.length,2);
  for (const detail of [{practice:true},{status:"lost"}]) {
    const changes=resultsFor({...finish,...detail,runId:JSON.stringify(detail),score:9000});
    assert.throws(()=>publicResult(changes[0]));
    rows=remember(rows,changes);
  }
  assert.equal(ranked(rows,{...board,sort:"recent"}).length,3);
  assert.deepEqual(ranked(rows,board).map(r=>r.score),[3130]);
  assert.deepEqual(ranked(rows,{...board,stage:3}).map(r=>r.score),[910]);
  for (const field of [{level:0},{lap:1},{control:"gamepad"}]) assert.deepEqual(ranked(rows,{...board,...field}),[]);
  const newer=Array.from({length:400},(_,i)=>({...full,id:"b"+i,score:i,posted:full.posted+i+1,frames:900+i}));
  const kept=remember(rows,newer);
  assert.equal(ranked(kept,board)[0].score,3130);
  assert.equal(ranked(kept,{...board,sort:"fast"})[0].frames,900);
  assert.equal(ranked(kept,{...board,sort:"recent"})[0].score,399);
  assert.deepEqual(resultsFor({...finish,stage:4}),[]);
});
const link = "https://id.test/try/league/api?";
const actor = n => ({id:"u-"+n.toString(16).padStart(64,"0")});
const base = {game:"wake-rush",difficulty:2,stage:0,lap:0,control:"all",sort:"best"};
const profile = {action:"profile",name:"Pilot",avatar:"owl"};
const post = (score,frames,control="touch") => ({action:"result",score,frames,control});
function fixture(t) {
  const db = catalogDb();
  t.after(db.close);
  return async (who,data,filters={},expected=200)=>{
    const body=JSON.stringify(data);
    const params=new URLSearchParams({...base,...filters});
    const request=new Request(link+params,body ? {method:"POST",body,headers:{
      origin:"https://id.test","content-type":"application/json","content-length":String(Buffer.byteLength(body)),
    }} : {});
    const response=await leagueResponse(request,db,who,()=>true);
    const result=await response.json();
    assert.equal(response.status,expected,JSON.stringify(result));
    return result.rows;
  };
}
test("oracle: public best and fastest per pilot, input buckets, ties, category isolation and withdrawal",async t=>{
  const ask=fixture(t), a=actor(1), b=actor(2);
  await ask(null,post(100,100),{},401);
  await ask(a,post(100,100),{},409);
  for (const p of [a,b]) await ask(p,profile);
  await ask(a,post(100,120));
  await ask(a,post(30,60,"keyboard"));
  await ask(b,post(100,200));
  const top=await ask(null);
  assert.deepEqual(top.map(x=>[x.score,x.rank]),[[100,1],[100,1]]);
  const fastest=await ask(null,undefined,{sort:"fast"});
  assert.deepEqual(fastest.map(x=>[x.score,x.frames]),[[30,60],[100,200]]);
  assert.equal((await ask(null,undefined,{sort:"recent"})).find(r=>r.id===a.id).score,30);
  assert.deepEqual((await ask(null,undefined,{control:"keyboard"})).map(r=>r.score),[30]);
  for (const filter of [{stage:1},{difficulty:0},{lap:1},{control:"mixed"}]) {
    assert.deepEqual(await ask(null,undefined,filter),[]);
  }
  for (const filter of [{stage:4},{lap:"01"},{control:"phone"},{difficulty:3},{sort:"unknown"},{extra:1}]) {
    await ask(a,post(200,300),filter,400);
  }
  for (const data of [post(2,0),post(-2,4),post(1,10000),post(4,6,"all"),{...post(5,9),practice:true},
    {...post(2,5),input:"private"},{action:"score",score:5000}]) await ask(a,data,{},400);
  await ask(a,{action:"withdraw"});
  assert.deepEqual((await ask(null)).map(r=>r.id),[b.id]);
  assert.deepEqual(await ask(null,undefined,{control:"keyboard"}),[]);
});
test("oracle: seeded submissions match independent score and time extrema across input switches",async t=>{
  const ask=fixture(t), a=actor(1);
  await ask(a,profile);
  let seed=73;
  const submitted=[];
  for(let i=0;i<110;i++){
    seed=(Math.imul(seed,1664525)+1013904223)>>>0;
    const entry=post(seed%1000,60+(seed>>>12)%300,seed%2 ? "pointer" : "gamepad");
    submitted.push(entry);
    await ask(a,entry);
  }
  for(const control of ["all","pointer","gamepad"]){
    const rows=submitted.filter(r=>control==="all"||r.control===control);
    assert.equal((await ask(null,undefined,{control}))[0].score,Math.max(...rows.map(r=>r.score)));
    assert.equal((await ask(null,undefined,{control,sort:"fast"}))[0].frames,Math.min(...rows.map(r=>r.frames)));
  }
});
