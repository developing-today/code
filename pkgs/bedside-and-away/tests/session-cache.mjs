// Oracle: W01 §8.6 protected-cache inventory, scoped to existing-session 401.
// Real app.js in a VM; no browser, auth provider, database or live service.
import fs from 'node:fs';
import vm from 'node:vm';
import assert from 'node:assert/strict';
import {webcrypto} from 'node:crypto';
const root=process.argv[2]||process.cwd();
const marker='PROTECTED-FIXTURE';
const deferred=()=>{let resolve;const promise=new Promise(r=>resolve=r);return {promise,resolve}};
const response=(status,body={})=>({ok:status>=200&&status<300,status,json:async()=>body});
async function fixture(){
 const els={},events={},storage=new Map([['bedaway-device','installation-id'],['bedaway-store','private-store'],['unrelated','keep']]);
 const element=()=>{const el={innerHTML:'',open:false,returnValue:'',onsubmit:null,close(){this.open=false},showModal(){this.open=true},setAttribute(){},removeAttribute(){}};Object.defineProperty(el,'textContent',{get(){return this.innerHTML.replace(/<[^>]*>/g,'')},set(value){this.innerHTML=String(value)}});return el};
 let handle=async()=>response(200,{stores:[]});let requests=0;
 const ctx=vm.createContext({console,URL,Intl,Date,crypto:webcrypto,window:{scrollTo(){}},document:{querySelector:s=>els[s]??=element(),querySelectorAll:()=>[],addEventListener:(type,fn)=>(events[type]??=[]).push(fn)},localStorage:{getItem:k=>storage.get(k)??null,setItem:(k,v)=>storage.set(k,v),removeItem:k=>storage.delete(k)},fetch:(...args)=>{requests++;return handle(...args)}});
 const run=s=>vm.runInContext(s,ctx);
 for(const file of ['seed.js','app.js'])vm.runInContext(fs.readFileSync(root+'/public/'+file,'utf8'),ctx,{filename:file});
 // Let the production automatic start finish before populating the protected inventory.
 await new Promise(resolve=>setImmediate(resolve));
 run(`doc={schema:1,base:initial(),state:initial(),history:[{before:{secret:'${marker}'},after:{secret:'${marker}'}}],undo:['secret-event'],redo:['secret-event']};doc.state.items=[{id:'secret-item',name:'${marker}'}];
 hub={stores:[{id:'private-store',name:'${marker}'}],invitations:[{email:'${marker}'}]};active={id:'private-store',name:'${marker}',role:'admin'};version=12;pending=true;
 userSettings={nickname:'${marker}',stores:{'private-store':{hidden:true}}};selected=new Set(['secret-item']);filter={q:'${marker}',tag:'secret-tag',owner:'${marker}',parent:'secret-parent'};preview=[{name:'${marker}'}];dragging='secret-item';reportGroup='Person';status='${marker}';searchQuery='${marker}';searchRows=[{name:'${marker}'}];searchDone=true;searchTruncated=true;
 app.innerHTML='${marker}';$('#storebar').innerHTML='${marker}';dlg('Private draft','${marker}',()=>{});modal.returnValue='${marker}';`);
 const inventory=()=>JSON.parse(run('JSON.stringify({doc,hub,active,version,pending,userSettings,selected:[...selected],filter,preview,dragging,reportGroup,status,searchQuery,searchRows,searchDone,searchTruncated,device})'));
 return {run,els,storage,inventory,setHandle:fn=>{handle=fn},requests:()=>requests};
}
function cleared(f){
 const x=f.inventory();
 assert.equal(x.doc,null,'document, snapshots and history discarded');
 assert.equal(x.hub,null,'stores and invitations discarded');assert.equal(x.active,null);
 assert.equal(x.version,0);assert.equal(x.pending,false);
 assert.deepEqual(x.userSettings,{nickname:'',showHidden:false,showArchived:false});
 assert.deepEqual(x.selected,[]);assert.deepEqual(x.filter,{q:'',tag:'',owner:'',parent:''});
 assert.deepEqual(x.preview,[]);assert.equal(x.dragging,'');assert.equal(x.reportGroup,'Category');assert.equal(x.status,'');
 assert.equal(x.searchQuery,'');assert.deepEqual(x.searchRows,[]);assert.equal(x.searchDone,false);assert.equal(x.searchTruncated,false);
 assert.equal(x.device,'installation-id');assert.equal(f.storage.get('bedaway-device'),'installation-id');
 assert.equal(f.storage.has('bedaway-store'),false);assert.equal(f.storage.get('unrelated'),'keep');
 assert.equal(f.els['#modal'].open,false);assert.equal(f.els['#modal'].returnValue,'');
 assert.equal(f.els['#dialogform'].innerHTML,'');assert.equal(f.els['#dialogform'].onsubmit,null,'draft closure detached');
 assert(!f.els['#app'].innerHTML.includes(marker));assert(!f.els['#storebar'].innerHTML.includes(marker));
 assert.match(f.els['#app'].innerHTML,/signin-with-chatgpt/);
}
const unauthorized=err=>err.status===401;
for(const code of [500,403]){
 const f=await fixture(),before=f.inventory();f.setHandle(async()=>response(code,{error:'ordinary failure'}));
 await assert.rejects(f.run("call('failure')"),err=>err.status===code);
 assert.deepEqual(f.inventory(),before,'non-401 errors preserve the workspace');
 assert.equal(f.els['#modal'].open,true);
 assert.equal(typeof f.els['#dialogform'].onsubmit,'function');assert.equal(f.storage.get('bedaway-store'),'private-store');
}
for(const invalidBody of [false,true]){
 const f=await fixture();f.setHandle(async()=>invalidBody?{ok:false,status:401,json:async()=>{throw Error('not JSON')}}:response(401,{error:marker}));
 await assert.rejects(f.run("call('expired')"),unauthorized);cleared(f);
 f.run("notice('Late error');goto('history');render()");cleared(f);
 const count=f.requests();await assert.rejects(f.run("boot()"),unauthorized);assert.equal(f.requests(),count,'expired page cannot start new protected requests');cleared(f);
}
// A pre-401 successful response is stale, whether fetch or JSON parsing finishes late.
for(const operation of ["openStore('private-store')","boot()","storeAccess()"]){
 for(const lateBody of [false,true]){
  const f=await fixture(),gate=deferred(),entered=deferred();
  f.setHandle(async path=>{
   if(path==='/api/expired')return response(401);
   entered.resolve();
   const body={stores:[{id:'private-store',name:marker}],store:{id:'private-store',name:marker},state:{items:[]},version:99,members:[{email:marker}]};
   if(lateBody)return {ok:true,status:200,json:()=>gate.promise.then(()=>body)};
   await gate.promise;return response(200,body);
  });
  const work=f.run(operation);const rejected=assert.rejects(work,unauthorized);
  await entered.promise;
  await assert.rejects(f.run("call('expired')"),unauthorized);cleared(f);
  gate.resolve();await rejected;cleared(f);
 }
}
// Clearing must not wait for a 401 error body that may itself be stalled.
{
 const f=await fixture(),body=deferred(),entered=deferred();
 f.setHandle(async()=>{entered.resolve();return {ok:false,status:401,json:()=>body.promise}});
 const work=f.run("call('expired')");const rejected=assert.rejects(work,unauthorized);
 await entered.promise;await new Promise(resolve=>setImmediate(resolve));cleared(f);
 body.resolve({error:marker});await rejected;cleared(f);
}
console.log('PASS existing-session 401 cache inventory, draft handler/DOM removal, installation preservation, non-401 preservation and stale response rejection (VM, not browser/auth QA).');
