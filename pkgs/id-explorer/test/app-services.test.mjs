import assert from "node:assert/strict";
import test from "node:test";
import { createAppServices, eligibleRun, mergeHistory, scoreHistory, soloPoints, soloFinished } from "../player/club/app-services.mjs";
import { finalScores, readBook, recordBest } from "../player/club/scores.mjs";

const trio={app_id:"trio-drop",score:84,lines:0,level:0,next:"L",ticks:0,phase:"over",
  run_schema:"id.run/v1",seed:1,tick:0,seq:0,round:1,paused:false,last_step_mode:"play",
  next_tick_assisted:false,adjusted:false,offline:false,settings_rev:0,cohort:"default",settings:{},ranked:true,
  app_result:{app_id:"trio-drop",result_kind:"score",metric:"points",cohort:"default",provenance:"self_reported",
    leaderboard_eligible:true,players:["player"],outcome:"finished",summary:"Game over: 84 points, 0 lines",score:84}};

test("terminal points, legacy records and repeat paints",()=>{
  const book=readBook(null);
  for (const id of ["asteroids","space-invaders"]) {
    const record={phase:"lost",score:0,app_result:{app_id:id,result_kind:"score",score:0,
      players:[id==="asteroids"?"pilot":"player"],outcome:"game_over"}};
    assert.deepEqual(finalScores(id,record),[0]);
    assert.equal(recordBest(book,id,record),true);
    assert.equal(recordBest(book,id,record),false);
    assert.equal(soloFinished(id,{...record,phase:"won",app_result:{...record.app_result,outcome:"wave_clear"}}),false);
    assert.deepEqual(finalScores(id,{...record,score:42}),[]);
    assert.deepEqual(finalScores(id,{...record,phase:"playing"}),[]);
  }
  const legacy={phase:"over",score:8,app_result:{app_id:"trio-drop",result_kind:"score",players:["player"],outcome:"finished"}};
  assert.equal(soloPoints("trio-drop",legacy),8);
  assert.equal(soloPoints("trio-drop",{...legacy,score:1000000}),null);
  assert.equal(soloPoints("trio-drop",{...legacy,run_schema:null}),null);
  assert.equal(soloPoints("trio-drop",trio),84);
  assert.equal(recordBest(book,"trio-drop",trio),true);
  assert.deepEqual(book.best["trio-drop/2"],[84,null,null,null]);
});

test("v1 eligibility requires matching guest, result and host flags",()=>{
  for (const change of [{app_id:"other"},{score:-1},{score:1.5},{run_schema:"id.run/v2"},
      {run_schema:undefined},{ranked:false},{offline:true},{next_tick_assisted:true},{adjusted:true},
      {cohort:"speed"},{settings:{easy:true}},{settings_rev:1},{paused:true}]) {
    assert.deepEqual(finalScores("trio-drop",{...trio,...change}),[]);
  }
  for (const change of [{app_id:"other"},{score:85},{cohort:"custom"},{leaderboard_eligible:false},
      {excluded_reason:"offline"},{metric:"time"},{provenance:"verified"},{players:["cpu"]}]) {
    assert.equal(soloPoints("trio-drop",{...trio,app_result:{...trio.app_result,...change}}),null);
  }
  const session={offline:false,nextTickAssisted:false,settingsChanged:false,truncated:false};
  assert.equal(eligibleRun(session,false),true);
  for (const key in session) assert.equal(eligibleRun({...session,[key]:true},false),false);
  assert.equal(eligibleRun(session,true),false);
  assert.equal(eligibleRun(null,false),false);
});

test("Asteroids oracle: only an unassisted normal-tier loss qualifies, including a zero score", () => {
  const loss = {
    phase:"lost", ticks:556, score:70, lives:0, wave:1, goal_wave:5, run_schema:"id.run/v1",
    paused:false, next_tick_assisted:false, tier:0, hints:0, steps:0, debt:0,
    app_result:{app_id:"asteroids", players:["pilot"], result_kind:"score", outcome:"game_over",
      score:70, leaderboard_eligible:true},
  };
  const score = record => soloPoints("asteroids",record);
  assert.equal(score(loss),70);
  assert.equal(score({...loss,score:0,app_result:{...loss.app_result,score:0}}),0);
  for (const field of Object.keys(loss)) {
    const partial = {...loss};
    delete partial[field];
    assert.equal(score(partial),null,field);
  }
  for (const patch of [{run_schema:"id.run/v2"},{tier:-1},{tier:1},{debt:5},{steps:1},{hints:1},
      {lives:1},{paused:true},{next_tick_assisted:true},{ticks:0},{wave:6},{goal_wave:6},{phase:"won"},
      {ranked:false},{adjusted:true},{offline:true},{cohort:"other"},{settings_rev:1}])
    assert.equal(score({...loss,...patch}),null,JSON.stringify(patch));
  for (const patch of [{app_id:"other"},{score:60},{outcome:"won"},{result_kind:"match"},{players:["peer"]},
      {leaderboard_eligible:false},{leaderboard_eligible:undefined},{excluded_reason:"practice"},{cohort:"other"}])
    assert.equal(score({...loss,app_result:{...loss.app_result,...patch}}),null,JSON.stringify(patch));
  assert.equal(score({...loss,score:71,app_result:{...loss.app_result,score:71}}),null);
  const partial = structuredClone(loss);
  delete partial.run_schema;
  delete partial.next_tick_assisted;
  delete partial.app_result.leaderboard_eligible;
  assert.equal(score(partial),null);
});

test("online services require host opt-in, an active session and no transport overrides",async()=>{
  let calls=0;
  const request=()=>{ calls++; };
  for (const options of [{hosted:false},{active:()=>false},{id:"x&leak=1"},
      ...["offline","private","iroh-node","graph_url","peer","tenant","relay"].map(k=>({params:new URLSearchParams(k+"=")}))]) {
    const svc=createAppServices({id:"asteroids",hosted:true,request,...options});
    assert.deepEqual(svc.discussions(),[]);
    await assert.rejects(svc.standings(2),/unavailable/);
  }
  assert.equal(calls,0);
});

test("host sends only a chosen action, with no save, session or query leakage",async()=>{
  const calls=[];
  const svc=createAppServices({id:"asteroids",hosted:true,params:new URLSearchParams("seed=secret"),
    request:async(...args)=>{ calls.push(args); return Response.json({rows:[]}); }});
  assert.deepEqual(svc.discussions().map(x=>x.href),["/try/player/?app=irc&room=asteroids","/try/player/?app=forums&room=asteroids"]);
  assert.equal(calls.length,0);
  await svc.standings(2);
  assert.equal(calls[0][1].body,undefined);
  for (const action of [{action:"score",score:0},{action:"profile",name:"Pilot",avatar:"cat"},
      {action:"follow",id:"user",follow:false},{action:"withdraw"}]) {
    await svc.standings(2,true,{...action,snapshot:"secret",seed:123,records:trio});
    const [path,opts]=calls.at(-1);
    assert.equal(path,"/try/league/api?game=asteroids&difficulty=2&following=1");
    assert.equal(opts.redirect,"error");
    assert.equal(opts.referrerPolicy,"no-referrer");
    assert.deepEqual(JSON.parse(opts.body),action);
  }
  await assert.rejects(svc.standings(2,false,{action:"snapshot"}),/Unknown/);
  assert.equal(calls.length,5);
});

test("solo adapters distinguish a cleared wall and a complete dice scorecard",()=>{
  const result=(app_id,score)=>({app_id,score,players:["player"],outcome:"finished",result_kind:"score"});
  const wall={score:400,lives:3,bricks_left:0,app_result:result("bricks",400)};
  assert.deepEqual(finalScores("bricks",wall),[400]);
  assert.deepEqual(finalScores("bricks",{...wall,bricks_left:1}),[]);
  assert.deepEqual(finalScores("bricks",{score:30,lives:0,bricks_left:37,app_result:result("bricks",30)}),[30]);
  const scores={ones:3,twos:6,threes:9,fours:12,fives:15,sixes:18,three_kind:0,
    four_kind:0,full_house:0,small_straight:0,large_straight:0,yacht:0,chance:17};
  const card={scores,total:115,app_result:result("yacht",115)};
  assert.deepEqual(finalScores("yacht",card),[115]);
  assert.deepEqual(finalScores("yacht",{...card,total:80}),[]);
  assert.deepEqual(finalScores("yacht",{...card,scores:{...scores,yacht:null}}),[]);
});

test("private history keeps ten recent and five top runs across loads, practice and player changes",()=>{
  const id="asteroids", row={id,player:0,score:20,at:1,practice:false};
  const runs=Array.from({length:35},(_,i)=>({...row,at:i+1,score:50-i,secret:"input"}));
  const personal=mergeHistory(runs,[{...row,practice:true,score:999,at:36}]);
  assert.equal(personal.length,15);
  assert.deepEqual(scoreHistory(personal,id,0,true).map(r=>r.score),[50,49,48,47,46]);
  assert.deepEqual(scoreHistory(personal,id,0).map(r=>r.at),[36,35,34,33,32,31,30,29,28,27]);
  const history=mergeHistory(personal,personal,[{...row,player:1},{...row,id:"trio-drop"}]);
  assert.equal(history.length,17);
  assert.deepEqual(readBook(JSON.stringify({history})).history,history);
  assert.ok(history.every(r=>!("secret" in r)));
  assert.deepEqual(mergeHistory({},[null,{...row,at:0},{...row,player:-1},{...row,score:1.5},
    {...row,practice:"false"},{...row,id:"other"}]),[]);
});

const campaign = {
  score:65, lives:0, bricks_left:35, level:1, best_combo:3, ticks:89, paused:false,
  won:false, grade:"F", hint_debt:0, mode:"normal", forfeited:false,
  app_result:{ app_id:"bricks", outcome:"finished", players:["player"], result_kind:"score", score:65 },
};
const scored = (score, changes={}) => ({
  ...campaign, ...changes, score, app_result:{...campaign.app_result,score},
});

test("Bricks oracle: a natural championship pays five wall bonuses and surviving lives exactly once", () => {
  // A single hit per rally gives 2000 base points, 750 clear points
  // and no combo bonus. A fresh normal game can gain one life on level 3.
  for (let lives=1; lives<=4; ++lives) {
    const points = 2750 + 100*lives;
    const win = {lives,level:5,best_combo:1,ticks:3500,bricks_left:0,won:true,grade:"S"};
    assert.equal(soloPoints("bricks",scored(points,win)),points);
    for (const wrong of [points-100,points-5,points+5,points+100])
      assert.equal(soloPoints("bricks",scored(wrong,win)),null);
    for (const invalid of [{level:4},{level:10},{won:false},{lives:0},{lives:5},{bricks_left:1}])
      assert.equal(soloPoints("bricks",scored(points,{...win,...invalid})),null);
  }
  assert.equal(soloPoints("bricks",scored(460,{level:2,best_combo:1,bricks_left:39,grade:"D"})),460);
});

test("Bricks property: one rally follows the capped hit schedule and a partial record cannot downgrade", () => {
  let points=0;
  for (let hit=1; hit<40; ++hit) {
    points += Math.min(10+5*(hit-1),50);
    const loss = {bricks_left:40-hit,best_combo:hit,grade:points>=100?"D":"F"};
    for (const offset of [-5,0,5])
      assert.equal(soloPoints("bricks",scored(points+offset,loss)),offset?null:points);
  }
  for (const prop of ["level","best_combo","paused","won","grade","hint_debt","mode","forfeited","ticks"]) {
    const loss = scored(50,{best_combo:1});
    delete loss[prop];
    assert.equal(soloPoints("bricks",loss),null,prop);
  }
  assert.equal(soloPoints("bricks",campaign),65);
  const session={header:{appId:"bricks"},offline:false,nextTickAssisted:false,settingsChanged:false,truncated:false};
  const eligible=text=>eligibleRun({...session,frames:[{kind:"input",payload:{text}}]},false);
  assert.equal(eligible("d"),true);
  for (const text of ["hint","h","quit","next","reset"]) assert.equal(eligible(text),false);
  for (const patch of [{forfeited:true},{hint_debt:1},{mode:"eased"},{mode:"escalated"},{paused:true},
      {lives:1},{level:0},{ticks:0},{best_combo:6},{grade:"S"},{score:70},{won:true}])
    assert.equal(soloPoints("bricks",{...campaign,...patch}),null,JSON.stringify(patch));
  for (const points of [50,64,75,100000])
    assert.equal(soloPoints("bricks",scored(points)),null);
});

test("Bricks oracle: classic and combo personal records survive reload without competing", () => {
  const book=readBook(null), legacy={score:400,lives:3,bricks_left:0,app_result:scored(400).app_result};
  assert.equal(recordBest(book,"bricks",legacy),true);
  assert.equal(recordBest(book,"bricks",campaign),true);
  const row={id:"bricks",player:0,at:1,score:400,practice:false};
  book.history=[row,{...row,score:65,scoringPolicy:"bricks-combo-v2"},
    {...row,score:65},{...row,scoringPolicy:"unknown"}];
  const restored=readBook(JSON.stringify(book));
  assert.equal(restored.best["bricks/2"][0],400);
  assert.equal(restored.best["bricks-combo-v2/2"][0],65);
  assert.equal(restored.history.length,2);
  assert.deepEqual(scoreHistory(restored.history,"bricks",0,true).map(r=>r.score),[400]);
  assert.deepEqual(scoreHistory(restored.history,"bricks",0,true,"bricks-combo-v2").map(r=>r.score),[65]);
});
