// Usage: node --test test/vale-bonds.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import {actVale, createVale, projectVale, validateVale} from "../realms/vale-rules.mjs";
import {bondGoal, bondPanel, friendshipPanel} from "../realms/vale-bonds.mjs";

function town() {
  let state=createVale(17);
  return {
    get state() {return state;},
    view(seat=1) {return projectVale(state,seat);},
    play(cmd,seat=1) {
      const before=JSON.stringify(state);
      const action=actVale(state,seat,cmd);
      assert.equal(JSON.stringify(state),before,cmd);
      state=JSON.parse(JSON.stringify(action.state));
      assert.ok(validateVale(state,17),cmd);
      assert.ok(action.message.length<=256,cmd);
      return action.message;
    },
    deny(cmd,seat=1) {
      const before=JSON.stringify(state);
      assert.throws(()=>actVale(state,seat,cmd),cmd);
      assert.equal(JSON.stringify(state),before,cmd);
    },
  };
}

const paths={
  mira:[["wood2","herb2"],["fish1","wood3"]],
  pip:[["herb1","fish1"],["wood1","wood2"]],
  orin:[["fish2","crystal1"],["crystal3","fish3"]],
};
const rewards={mira:["herb","lure"],pip:["fish","pie"],orin:["stone","crystal"]};

test("oracle: each of 12 story routes reloads between clues, pays once and unlocks the chosen dawn supply",()=>{
  for(const [id,choices] of Object.entries(paths))for(const [i,sites] of choices.entries())for(const end of [3,4]) {
    const g=town();
    const goal=()=>bondGoal(g.view(),id)?.id;
    const panel=()=>bondPanel(g.view(),id);
    const hero=()=>g.view().player;
    assert.equal(goal(),id);
    assert.ok(panel().includes('data-cmd="reply '+id+' '+(i+1)+'"'));
    g.play("reply "+id+" "+(i+1));
    g.deny("reply "+id+" 1");
    g.deny("reply "+id+" 3");
    g.deny("errand "+id);
    if(id==="orin") {
      assert.equal(goal(),i===0?"bridge":"tower");
      g.deny("gather "+sites[0]);
      for(const cmd of ["gather wood1","gather wood2","gather stone1","build bridge"])g.play(cmd);
      if(i===1)for(const cmd of ["gather crystal1","gather stone2","gather stone3","build tower"])g.play(cmd);
    }
    for(const site of sites) {
      assert.equal(goal(),site);
      assert.ok(friendshipPanel(g.view()).includes('data-visit="'+site+'"'));
      g.play("gather "+site);
    }
    assert.equal(goal(),id);
    g.deny("errand "+id);
    assert.ok(panel().includes('data-cmd="reply '+id+" "+end+'"'));
    g.play("reply "+id+" "+end);
    g.deny("reply "+id+" "+end);
    const {coin,xp}=hero();
    g.play("errand "+id);
    assert.equal(hero().coin,coin+5);
    assert.equal(hero().xp,xp+6);
    assert.equal(goal(),undefined);
    g.deny("errand "+id);
    g.deny("reply "+id+" 1");
    for(const day of [2,3]) {
      if(day===3)g.play("gather wood1");
      const before={...hero().bag};
      g.play("rest fire");
      const [every,third]=rewards[id];
      if(end===3)before[every]++;
      if(end===4 && day===3)before[third]++;
      assert.deepEqual(hero().bag,before,id+" day "+day);
    }
  }
});

test("oracle: clues require fresh, ordered harvests and a locked tier cannot be skipped",()=>{
  const g=town();
  g.play("gather wood2");
  g.play("reply mira 1");
  g.play("gather herb2");
  assert.equal(g.view().player.bonds.mira.step,0);
  assert.equal(bondGoal(g.view(),"mira").id,"fire");
  g.play("rest fire");
  g.play("gather herb2");
  g.play("gather wood2");
  assert.equal(g.view().player.bonds.mira.step,1);
  g.deny("reply mira 4");
  g.play("rest fire");
  g.play("gather herb2");
  assert.equal(g.view().player.bonds.mira.step,2);
  g.play("reply orin 2");
  g.deny("gather crystal3");
  assert.equal(bondGoal(g.view(),"orin").id,"tower");
});

test("oracle: favorite gifts and chats have separate daily bounds, fifth heart grants both rewards and neighbors keep private progress",()=>{
  const g=town();
  g.play("talk mira");
  assert.ok(!Object.hasOwn(g.view().player,"bonds"),"old player data needs no migration");
  g.deny("bring mira herb");
  g.play("reply mira 2",2);
  g.play("reply mira 1");
  g.play("gather wood2");
  g.play("gather herb2");
  g.deny("bring mira wood");
  const mint=g.view().player.bag.herb;
  g.play("bring mira herb");
  assert.equal(g.view().player.bag.herb,mint-1);
  g.deny("bring mira herb");
  g.play("reply mira 4");
  g.play("errand mira");
  assert.match(bondPanel(g.view(),"mira"),/4 of 5 hearts/);
  const {coin,xp}=g.view().player;
  g.play("reply mira 5");
  g.deny("reply mira 6");
  g.play("rest fire");
  g.play("reply mira 6");
  g.play("bring mira herb");
  assert.match(bondPanel(g.view(),"mira"),/5 of 5 hearts/);
  assert.equal(g.view().player.coin,coin);
  assert.equal(g.view().player.xp,xp);
  g.play("gather herb1");
  const before={...g.view().player.bag};
  g.play("rest fire");
  assert.equal(g.view().player.bag.herb,before.herb+1);
  assert.equal(g.view().player.bag.lure,before.lure+1);
  g.deny("bring mira herb");
  assert.equal(g.view(2).player.bonds.mira.step,0);
  assert.equal(g.view(2).player.bonds.mira.path,2);
  assert.ok(!Object.hasOwn(g.view(2).neighbors[0],"bonds"));
  assert.ok(g.view(2).news.some(entry=>entry.includes("A bell in the grass")));
});

test("oracle: invalid story IDs, future dates, impossible trails and unbounded fields have no valid save",()=>{
  const g=town();
  for(const cmd of ["reply constructor 1","reply pip 01","reply orin 5","errand unknown","bring pip clay"])
    g.deny(cmd);
  g.play("reply pip 1");
  const original=g.state.players[1].bonds.pip;
  const edits=[{path:"1"},{path:3},{step:3},{end:4},{done:true},{given:2,gifts:1},
    {gifts:2,given:1},{asked:1,ask:6},{ask:5},{extra:"x"},{done:1},{step:-1}];
  for(const invalid of [null,0,[],{pip:null},{unknown:original},...edits.map(e=>({pip:{...original,...e}}))]){
    const copy=structuredClone(g.state);
    copy.players[1].bonds=invalid;
    assert.equal(validateVale(copy,17),false,JSON.stringify(invalid));
  }
});
