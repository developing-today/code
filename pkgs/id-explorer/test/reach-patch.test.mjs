import {test} from "node:test";
import assert from "node:assert/strict";
import {compactVista,expandVista} from "../reach/protocol.mjs";

const ship=(z,j,n)=>[j.toString(16).padStart(16,"0"),
  z%64*64+(n&63), (z>>6)*64+((n>>6)&63), n%4, n%6];
const frame=(z,n)=>({t:"frame",z,seq:1,n,mask:0,
  players:Array.from({length:Math.min(n,64)},(_,j)=>ship(z,j,j))});
const view=(key=1)=>({t:"vista",key,frames:[frame(0,64),frame(4095,64),frame(63,32),frame(4032,0)]});
const wire=p=>JSON.parse(JSON.stringify(p));

test("oracle: every reconstructed position equals the original frame including the last slot, both seams and all six hulls",()=>{
  let old=view(),decoded=expandVista(wire(old),null);
  for(let step=2;step<=512;step++) {
    const current=wire(old);
    current.key++;
    const f=current.frames[step%3];
    f.seq++;
    f.mask|=1<<(step%16);
    const j=(step*7)%f.n;
    f.players[j]=ship(f.z,j,Math.imul(step,137));
    if(step===2) current.frames[1].players[63]=ship(4095,63,4095);
    const patch=compactVista(current,old);
    assert.equal(patch.t,"patch");
    assert.ok(JSON.stringify(patch).length<JSON.stringify(current).length/10);
    const next=expandVista(wire(patch),decoded);
    assert.deepEqual(next,current);
    assert.deepEqual(decoded,old);
    old=current;
    decoded=next;
  }
});

test("oracle: membership, interest, upstream resets and rollover require a new full view",()=>{
  const before=view();
  for(const change of [
    v=>v.frames.pop(),
    v=>v.frames[0].players.reverse(),
    v=>v.frames[0]=frame(0,65),
    v=>v.frames[1].seq=0,
    v=>v.frames[2]=frame(1,32),
    v=>v.key=0,
  ]) {
    const after=view(2);
    change(after);
    assert.equal(compactVista(after,before),after);
    assert.deepEqual(expandVista(wire(after),before),after);
  }
  const legacy=view();
  delete legacy.key;
  assert.equal(expandVista(legacy,null),legacy);
  assert.throws(()=>expandVista({t:"patch",key:2,base:1,changes:[]},legacy));
});

test("oracle: lost baselines and malformed edits fail atomically",()=>{
  const before=view(), patch={t:"patch",key:2,base:1,changes:[[0,2,7,55]]};
  assert.throws(()=>expandVista(patch,null));
  assert.throws(()=>expandVista(patch,view(2)));
  for(const edit of [
    [null,1,1], [0,7,8], [4,2,3], [1,0,1], [1,2,65536], [1,2,0,1,2],
    [1,2,0,6<<14], [1,2,0,-1], [1,2,0,1<<23], [2,2,1,32<<17], [3,2,0,1],
    [1,1,2,1.5], [1,2], null,
  ]) {
    assert.throws(()=>expandVista({...patch,changes:[...patch.changes,edit]},before));
    assert.deepEqual(before,view());
  }
});
