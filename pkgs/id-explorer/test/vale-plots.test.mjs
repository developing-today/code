// Usage: node --test test/vale-plots.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { actVale, createVale, validateVale, projectVale } from "../realms/vale-rules.mjs";
import { land } from "../realms/vale-land.mjs";
import { lotsites, plotPanel, plotTown, plotVisual } from "../realms/vale-plots.mjs";

// A fresh save is loaded after each action. Neither accepted nor rejected
// commands may edit the previous town, even through a shared nested array.
function session(start=createVale(17)) {
  let state=start;
  const view=(id=1)=>projectVale(state,id);
  const hero=(id=1)=>view(id).player;
  const play=(cmd,seat=1)=>{
    const prior=structuredClone(state);
    const result=actVale(state,seat,cmd);
    assert.deepEqual(state,prior,cmd);
    assert.ok(result.message.length>0 && result.message.length<=256);
    state=JSON.parse(JSON.stringify(result.state));
    assert.deepEqual(state,result.state);
    assert.ok(validateVale(state,17),cmd);
    assert.equal(state.rev,prior.rev+1);
  };
  const reject=(cmd,seat=1)=>{
    const prior=structuredClone(state);
    assert.throws(()=>actVale(state,seat,cmd),{name:"Error"},cmd);
    assert.deepEqual(state,prior,cmd);
  };
  // At most two trips are needed by any one call below.
  function gather(item,n=1) {
    for (let trip=0;hero().bag[item]<n && trip<2;trip++) {
      const site=item+"1";
      if (!hero().energy || hero().spent.includes(site)) play("rest fire");
      play("gather "+site);
    }
    assert.ok(hero().bag[item]>=n,item);
  }
  return {view,hero,play,reject,gather,get state(){return state;}};
}

test("oracle: shared construction preserves credit, owner rights and a separate working day for each resident",()=>{
  const g=session(), {play,reject,hero,view}=g;
  const legacy=structuredClone(g.state);
  delete legacy.plots;
  assert.ok(validateVale(legacy,17));
  assert.equal(plotPanel(view(),"mira"),"");
  assert.deepEqual(plotVisual(view(),"mira"),{});
  for (const seat of [1,2]) {
    play("gather wood1",seat);
    play("gather stone1",seat);
  }
  reject("plan plot8 mill");
  reject("plan plot1 constructor");
  reject("plan mira mill");
  reject("tend plot1");
  play("plan plot1 mill");
  reject("plan plot2 kitchen");
  reject("plan plot1 mill",2);
  reject("trim plot1 jade");
  reject("supply plot1 herb",2);
  reject("tend plot1",2);
  play("supply plot1 wood",2);
  assert.equal(hero(2).help,1);
  reject("supply plot1 wood");
  play("supply plot1 stone");
  assert.equal(hero().builds,1);
  reject("trim plot1 jade",2);
  play("trim plot1 jade");
  reject("trim plot1 jade");
  reject("trim plot1 forged");
  const q=view(2).plots.plot1;
  assert.deepEqual(q,{owner:1,type:"mill",level:1,trim:"jade",
    loads:[[1,"wood"],[2,"wood"],[1,"stone"]]});
  assert.deepEqual(q,g.state.plots.plot1);
  assert.equal(view(2).neighbors[0].bag,undefined);
  assert.ok(plotTown(view(2)).includes("Sawmill"));
  assert.match(plotPanel(view(),"plot1"),/data-trim="jade"/);
  assert.doesNotMatch(plotPanel(view(2),"plot1"),/data-cmd="trim /);
  const art=land(view(2)).objects.find(o=>o.id==="plot1");
  assert.equal(art.kind,"workshop");
  assert.equal(art.trim,"jade");
  assert.equal(art.level,1);
  assert.equal(art.blocking,false);
  for (const seat of [1,2]) {
    const prev=hero(seat);
    play("tend plot1",seat);
    assert.equal(hero(seat).bag.wood,prev.bag.wood+2);
    assert.equal(hero(seat).bag.stone,prev.bag.stone-1);
    assert.equal(hero(seat).energy,prev.energy-1);
    reject("tend plot1",seat);
  }
  play("rest fire");
  reject("tend plot1");
  play("gather stone1");
  play("tend plot1");
  reject("tend plot1",2);
});

test("oracle: all six sites can open, no third duplicate, each service gains one unit on upgrade",()=>{
  const g=session(), {play,reject,hero,gather}=g;
  const service=[
    ["mill","stone","wood",2],["mill","stone","wood",2],
    ["grove","wood","herb",2],["yard","wood","stone",1],
    ["kitchen","herb","tea",1],["grove","wood","herb",2],
  ];
  assert.equal(lotsites.length,service.length);
  for (const [i,[site]] of lotsites.entries()) {
    const [type,input,output,amount]=service[i];
    gather("wood",4);
    gather("stone",3);
    gather("herb",2);
    if (i>1) reject("plan "+site+" mill");
    play("plan "+site+" "+type);
    play("supply "+site+" wood");
    play("supply "+site+" stone");
    for (const level of [1,2]) {
      assert.equal(g.state.plots[site].level,level);
      if (hero().spent.includes(site)||!hero().energy) play("rest fire");
      gather(input);
      const prior=hero();
      play("tend "+site);
      assert.equal(hero().bag[input],prior.bag[input]-1);
      assert.equal(hero().bag[output],prior.bag[output]+amount+level-1);
      reject("tend "+site);
      if (level===2) break;
      for (const item of ["wood","herb","stone","stone","wood"]) {
        gather(item);
        play("supply "+site+" "+item);
      }
    }
    reject("supply "+site+" wood");
    reject("plan "+site+" "+type);
  }
});

function* permutations(items) {
  if (!items.length) return yield [];
  for (const k of new Set(items)) {
    const rest=items.slice();
    rest.splice(rest.indexOf(k),1);
    for (const suffix of permutations(rest)) yield [k,...suffix];
  }
}

test("oracle: all 30 upgrade orders consume exactly two timber, two slate and one mint",()=>{
  const start=session();
  for (const id of ["wood1","wood2","stone1","stone2","herb1"]) start.play("gather "+id);
  start.play("plan plot6 mill");
  start.play("supply plot6 stone");
  start.play("supply plot6 wood");
  const {wood,stone,herb}=start.hero().bag;
  let n=0;
  for (const items of permutations(["wood","wood","stone","stone","herb"])) {
    const g=session(start.state);
    for (const item of items) g.play("supply plot6 "+item);
    assert.equal(g.state.plots.plot6.level,2);
    assert.equal(g.hero().bag.wood,wood-2);
    assert.equal(g.hero().bag.stone,stone-2);
    assert.equal(g.hero().bag.herb,herb-1);
    n++;
  }
  assert.equal(n,30);
});

test("oracle: fabricated owners, impossible bills, item overflows and unbounded plot data are refused",()=>{
  const g=session();
  for (const cmd of ["gather wood1","gather stone1","plan plot1 mill","supply plot1 wood","supply plot1 stone"])
    g.play(cmd);
  for (const mutate of [
    s=>s.plots=null, s=>s.plots=[], s=>s.plots.plot7=s.plots.plot1,
    s=>s.plots.plot1.owner=2, s=>s.plots.plot1.type="constructor",
    s=>s.plots.plot1.level=2, s=>s.plots.plot1.trim=["jade"],
    s=>s.plots.plot1.loads[1]=[3,"wood"], s=>s.plots.plot1.loads[1]=[1,"stone"],
    s=>s.plots.plot1.loads[0]=[1,"herb"], s=>s.plots.plot1.loads[2]=null,
    s=>s.plots.plot1.loads[2].push(1), s=>s.plots.plot1.extra=17,
    s=>s.plots.plot1.loads.push(...Array(6).fill([1,"wood"])),
  ]) {
    const copy=structuredClone(g.state);
    mutate(copy);
    assert.equal(validateVale(copy,17),false);
  }
  const full=structuredClone(g.state);
  full.players[1].bag.wood=9998;
  session(full).reject("tend plot1");
  const tired=structuredClone(g.state);
  tired.players[1].energy=0;
  session(tired).reject("tend plot1");
});
