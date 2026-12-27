import assert from 'node:assert/strict';
import {historyTransition} from '../worker/history.mjs';
const before={items:[{id:'a',name:'A',qty:1},{id:'b',name:'B',qty:1}],notes:[]};
const after=structuredClone(before);after.items[0].qty=2;
const event={id:'original',operation:'change',before,after};
const current=structuredClone(after);current.items[1].name='B edited later';
const undo=historyTransition({current,event,action:'undo',latest:null});
assert.equal(undo.items[0].qty,1);assert.equal(undo.items[1].name,'B edited later');
const redo=historyTransition({current:undo,event,action:'redo',latest:{operation:'history.undo'}});
assert.deepEqual(redo,current);
assert.throws(()=>historyTransition({current:{...current,items:[{id:'a',name:'A',qty:99},current.items[1]]},event,action:'undo'}),/conflict/i);
assert.throws(()=>historyTransition({current,event,action:'undo',latest:{operation:'history.undo'}}),/already undone/i);
assert.throws(()=>historyTransition({current,event,action:'redo'}),/undo first/i);
const group={id:'group',kind:'virtual',name:'Group',parent:''};
const grouped={...after,items:[{...after.items[0],parent:'group'},after.items[1],group]};
const groupEvent={id:'grouping',operation:'variants',before:after,after:grouped};
assert.deepEqual(historyTransition({current:grouped,event:groupEvent,action:'undo'}),after);
const changedGroup=structuredClone(grouped);changedGroup.items[2].name='Edited';
assert.throws(()=>historyTransition({current:changedGroup,event:groupEvent,action:'undo'}),/conflict/i);
const restored=historyTransition({current:after,event:groupEvent,action:'redo',latest:{operation:'history.undo'}});assert.deepEqual(restored,grouped);
assert.throws(()=>historyTransition({current,event:{...event,operation:'steering'},action:'undo'}),/unsupported/i);
assert.throws(()=>historyTransition({current,event:{...event,after:{...after,access:{}}},action:'undo'}),/protected/i);
console.log('PASS history: inverse patches, unrelated edits, conflicts, lifecycle, variant IDs and protected state.');
// Property oracle: inverse then forward preserves unrelated records, for 1,000 generated edits.
for(let i=0;i<1000;i++){
 const b={items:[{id:'x',qty:i},{id:'y',qty:i+1}]},a=structuredClone(b);a.items[0].qty=i+3;
 const c=structuredClone(a);c.items[1].qty=i+99;
 const e={operation:'change',before:b,after:a};
 const u=historyTransition({current:c,event:e,action:'undo'});
 assert.equal(u.items[0].qty,i);assert.equal(u.items[1].qty,i+99);
 assert.deepEqual(historyTransition({current:u,event:e,action:'redo',latest:{operation:'history.undo'}}),c);
}
console.log('PASS: 1,000 inverse/redo noninterference cases.');

// Oracle: malformed or over-budget inputs produce a controlled 409 before cloning/equality/patching.
const rejected=fn=>assert.throws(fn,e=>e.status===409&&/^Invalid historical snapshot/.test(e.message));
const nested=depth=>{let value=null;for(let i=0;i<depth;i++)value={child:value};return value};
const transition=(value,slot='before')=>historyTransition({current:{},event:{operation:'change',before:{},after:{},...(slot==='current'?{}:{[slot]:value})},...(slot==='current'?{current:value}:{}),action:'undo'});
for(const slot of ['current','before','after']){
 for(const value of [null,[],{value:undefined},{value:NaN},{value:Infinity},{value:1n},{value:()=>{}},{value:new Date()},nested(10000)])rejected(()=>transition(value,slot));
 const cycle={};cycle.self=cycle;rejected(()=>transition(cycle,slot));
 const sparse=Array(1),extra=[];extra.custom=true;
 const symbol={[Symbol('not JSON')]:true},hidden={};Object.defineProperty(hidden,'value',{value:true});
 for(const value of [{values:sparse},{values:extra},symbol,hidden])rejected(()=>transition(value,slot));
 const accessor={};Object.defineProperty(accessor,'value',{enumerable:true,get(){throw Error('Getter must not run')}});rejected(()=>transition(accessor,slot));
}
// Independent size model: root depth 0; every value is a node; keys and string values consume text.
// Constants are deliberate contract assertions, not implementation-derived expected results.
for(const [valid,invalid] of [
 [nested(64),nested(65)],
 [{values:Array(99998).fill(null)},{values:Array(99999).fill(null)}],
 [{s:'x'.repeat(4*1024*1024-1)},{s:'x'.repeat(4*1024*1024)}]
]){
 assert.deepEqual(historyTransition({current:valid,event:{operation:'change',before:valid,after:valid},action:'undo'}),valid);
 for(const slot of ['current','before','after'])rejected(()=>transition(invalid,slot));
}
// Shared acyclic subtrees serialize as repeated JSON values; null-prototype records are valid too.
const sharedLeaf={value:'shared'},sharedTree={a:sharedLeaf,b:sharedLeaf},nullProto=Object.assign(Object.create(null),{value:true});
for(const value of [sharedTree,{value:nullProto}]){
 assert.deepEqual(historyTransition({current:value,event:{operation:'change',before:value,after:value},action:'undo'}),structuredClone(value));
}
// Generated oracle: valid legacy JSON trees invert and redo without losing unrelated nested edits.
let randomSeed=11767;
const random=n=>{randomSeed=(Math.imul(randomSeed,1664525)+1013904223)>>>0;return randomSeed%n};
const tree=depth=>depth===0?[null,true,false,random(1000),'emoji 👩‍💻'][random(5)]:random(2)?{left:tree(depth-1),right:tree(depth-1)}:[tree(depth-1),tree(depth-1)];
for(let i=0;i<200;i++){
 const b={value:tree(1+random(5)),unrelated:tree(2)},a={...b,value:{changed:i}},c={...a,unrelated:tree(3)};
 const e={operation:'change',before:b,after:a};
 const u=historyTransition({current:c,event:e,action:'undo'});
 assert.deepEqual(u,{...b,unrelated:c.unrelated});
 assert.deepEqual(historyTransition({current:u,event:e,action:'redo',latest:{operation:'history.undo'}}),c);
}
console.log('PASS: bounded JSON history, exact depth/node/text boundaries, controlled rejection and generated legacy noninterference.');
