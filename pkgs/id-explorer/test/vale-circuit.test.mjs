// Oracle: the clock advances on a legal move, and only the next ring counts.
import {test} from "node:test";
import assert from "node:assert/strict";
import {course,circuit} from "../realms/vale-circuit.mjs";
import {createVale,projectVale} from "../realms/vale-rules.mjs";
import {land} from "../realms/vale-land.mjs";

test("Firefly records require ordered rings within budget and never change the save",()=>{
  for(let i=0;i<3;i++){
    const c=circuit(i),{sites}=c;
    assert.equal(c.tick(5000).state,"ready");
    assert.equal(c.tick(5900,sites[1].x,sites[1].y).n,0);
    let result;
    for(const [j,{x,y}] of sites.entries()){
      result=c.tick(6000+j*400,x,y);
      assert.equal(result.n,j+1);
    }
    assert.equal(result.state,"won");
    assert.deepEqual(c.tick(9999999,0,0),result);
    const late=circuit(i);
    late.tick(0,1,1);
    assert.equal(late.tick(60000).state,"late");
    assert.equal(late.tick(60001,sites[0].x,sites[0].y).n,0);
  }
});
test("Every course ring is walkable across the 64 towns with its required bridge",()=>{
  for(let i=0;i<3;i++)for(let world=1;world<=64;world++){
    const state=createVale(world);
    if(i===2)state.levels.bridge=1;
    const original=JSON.stringify(state);
    const {objects,ground}=land(projectVale(state,1));
    for(const {x,y} of course(i)){
      assert(!objects.some(o=>o.x===x&&o.y===y&&o.blocking!==false),"blocked "+x+","+y);
      assert(!["water","rock"].includes(ground[y][x]));
    }
    assert.equal(JSON.stringify(state),original);
  }
});
