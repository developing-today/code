import {test} from "node:test";
import assert from "node:assert/strict";
import {actVale,createVale,projectVale,validateVale} from "../realms/vale-rules.mjs";
import {validLook} from "../realms/vale-look.mjs";

test("Avatar bounds and old saves preserve bags and quests with no default migration",()=>{
  let s=actVale(createVale(17),1,"talk mira").state;
  const old=JSON.stringify(s);
  assert.equal(s.players[1].look,undefined);
  assert.equal(s.players[1].bonds,undefined);
  assert.equal(s.plots,undefined);
  assert(validateVale(JSON.parse(old),17));
  for(const n of [-1,46656,.5,Infinity,null,"216",{}])assert.equal(validLook(n),false);
  for(const bad of ["-0","-1","00","01","46656","1e1","2 5","red"]){
    assert.throws(()=>actVale(s,1,"dress "+bad));
    assert.equal(JSON.stringify(s),old);
  }
  const v=projectVale(s,1);
  for(const n of [1,216,46655,0]){
    s=JSON.parse(JSON.stringify(actVale(s,1,"dress "+n).state));
    assert.equal(validateVale(s,17),true);
    assert.equal(projectVale(s,2).neighbors[0].look,n);
    const {look,...rest}=s.players[1];
    assert.equal(look,n);
    assert.deepEqual(rest,v.player);
  }
  s.players[1].look=46656;
  assert.equal(validateVale(s,17),false);
});

test("Only the requested gift closes a request and the bartering view keeps friendship details private",()=>{
  let s=createVale(1);
  const issue=(me,cmd)=>{s=actVale(s,me,cmd).state;assert(validateVale(s,1));};
  issue(1,"reply mira 1");
  issue(1,"request wood");
  issue(2,"gather wood1");
  issue(2,"gather herb1");
  const seen=()=>projectVale(s,2).neighbors[0];
  assert.equal(seen().request,"wood");
  assert(!("bonds" in seen()||"bag" in seen()));
  issue(2,"gift 1 herb");
  assert.equal(seen().request,"wood");
  issue(2,"gift 1 wood");
  assert.equal(seen().request,null);
  assert.equal(s.players[1].bag.wood,1);
  assert.equal(s.players[2].bag.wood,1);
  issue(1,"request stone");
  issue(1,"request none");
  assert.equal(seen().request,null);
  for(const bad of ["coin","1","constructor"])assert.throws(()=>issue(1,"request "+bad));
  s.players[1].request="unknown";
  assert.equal(validateVale(s,1),false);
});
