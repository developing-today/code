import {DatabaseSync} from 'node:sqlite';
import {readFileSync} from 'node:fs';
import assert from 'node:assert/strict';
import {api} from '../worker/api.mjs';
const sql=new DatabaseSync(':memory:');
sql.exec(readFileSync(new URL('../drizzle/0000_tracker.sql',import.meta.url),'utf8'));
sql.exec(readFileSync(new URL('../drizzle/0001_store_defaults.sql',import.meta.url),'utf8'));
const db={prepare(q){let binds=[];return {bind(...v){binds=v;return this},async first(){return sql.prepare(q).get(...binds)||null},async all(){return {results:sql.prepare(q).all(...binds)}},async run(){const r=sql.prepare(q).run(...binds);return {meta:{changes:Number(r.changes)}}}}},async batch(statements){sql.exec('BEGIN');try{const results=[];for(const s of statements)results.push(await s.run());sql.exec('COMMIT');return results}catch(e){sql.exec('ROLLBACK');throw e}}};
const state={items:[],tags:[],people:['Shared'],notes:[],inventory:[],prefs:{},rules:{},recs:{},overrides:{}};
async function call(path,{user='alice',email=user+'@example.com',data,origin='https://app.test',headers={}}={}){const r=await api(new Request('https://app.test/api/'+path,{method:data?'POST':'GET',headers:{'oai-authenticated-user-id':user,'oai-authenticated-user-email':email,...(data?{'origin':origin,'content-type':'application/json'}:{}),...headers},...(data?{body:JSON.stringify(data)}:{})}),{DB:db});return [r.status,await r.json()]}
assert.equal((await call('bootstrap',{user:''}))[0],401);
assert.equal((await call('stores',{data:{},origin:'https://evil.test'}))[0],403);
let [code,r]=await call('stores',{data:{name:'Home',type:'private',initialState:state}});assert.equal(code,201);const sid=r.store.id;
assert.equal((await call('stores/'+sid,{user:'bob'}))[0],404);
assert.equal((await call('stores/'+sid+'/invites',{data:{email:'bob@example.com'}}))[0],409);
const after={...state,items:[{id:'one',name:'Lamp',tags:[],attributes:[]}]};
const event={id:'ev_1',label:'Add lamp',after,before:{forged:true},actor:'FAKE'};
[code,r]=await call('stores/'+sid+'/events',{data:{expectedVersion:0,event}});assert.equal(code,200);assert.equal(r.version,1);assert.deepEqual(r.event.before,state);assert.equal(r.event.actor,'alice@example.com');
assert.equal((await call('stores/'+sid+'/events',{data:{expectedVersion:0,event:{...event,id:'ev_2'}}}))[0],409);
[code,r]=await call('stores/'+sid+'/events',{data:{expectedVersion:0,event}});assert.equal(code,200);assert.equal(r.duplicate,true);
await call('stores/'+sid+'/settings',{data:{type:'shared'}});
[code,r]=await call('stores/'+sid+'/invites',{data:{email:'bob@example.com',role:'reader'}});assert.equal(code,201);const iid=r.invitation.id;
assert.equal((await call('invites/'+iid+'/respond',{user:'mallory',data:{action:'accept'}}))[0],404);
assert.equal((await call('invites/'+iid+'/respond',{user:'bob',data:{action:'accept'}}))[0],200);
for(const action of ['accept','decline']){const [replayCode,replay]=await call('invites/'+iid+'/respond',{user:'bob',data:{action}});assert.equal(replayCode,409);assert.equal(replay.status,'accepted')}
assert.equal((await call('stores/'+sid,{user:'bob'}))[0],200);
assert.equal((await call('stores/'+sid+'/events',{user:'bob',data:{expectedVersion:1,event:{...event,id:'ev_3'}}}))[0],403);
assert.equal((await call('stores/'+sid+'/access',{user:'bob'}))[0],403);
await call('stores/'+sid+'/members/bob',{data:{role:'editor'}});
[code,r]=await call('stores/'+sid+'/events',{user:'bob',data:{expectedVersion:1,event:{...event,id:'ev_3'}}});assert.equal(code,200);assert.equal(r.event.actorId,'bob');
await call('stores/'+sid+'/settings',{data:{archived:true}});
assert.equal((await call('stores/'+sid+'/events',{user:'bob',data:{expectedVersion:2,event:{...event,id:'ev_4'}}}))[0],409);
await call('stores/'+sid+'/settings',{data:{archived:false,type:'private'}});
assert.equal((await call('stores/'+sid,{user:'bob'}))[0],404);
assert.equal((await call('stores/'+sid+'/members/alice',{data:{role:'remove'}}))[0],403);
await call('settings',{data:{nickname:'Alice',showHidden:true}});
assert.equal((await call('bootstrap'))[1].settings.nickname,'Alice');
assert.equal((await call('bootstrap',{user:'bob'}))[1].settings.nickname,'');
assert.equal((await call('bootstrap',{user:'bob'}))[1].stores.length,0);
console.log('PASS: auth, origin, private/shared isolation, roles, archive, concurrency, idempotency, before/actor provenance, invites, per-user settings.');
[code,r]=await call('provision',{data:{initialState:after}});assert.equal(code,200);
const personal=r.personalStoreId,shared=r.defaultSharedStoreId;
assert(personal&&shared);
assert.equal(r.stores.find(s=>s.id===personal).name,'Alice personal store');
const repeat=(await call('provision',{data:{initialState:state}}))[1];
assert.equal(repeat.personalStoreId,personal);assert.equal(repeat.defaultSharedStoreId,shared);
assert.equal((await call('stores/'+personal))[1].state.items.length,0);
[code,r]=await call('provision',{user:'bob',data:{initialState:state}});
assert.equal(code,200);assert.notEqual(r.personalStoreId,personal);assert.equal(r.defaultSharedStoreId,null);
assert.equal(r.stores.find(s=>s.id===r.personalStoreId).name,'Personal');
assert.equal((await call('bootstrap'))[1].personalStoreId,personal);
assert.equal((await call('stores/'+shared,{user:'bob'}))[0],404);
[code,r]=await call('stores',{data:{name:'Open lamps',type:'open',initialState:after}});
assert.equal(code,201);const open=r.store.id;assert.equal(r.store.type,'open');assert.equal(r.state.items.length,0);
await call('stores/'+open+'/events',{data:{expectedVersion:0,event:{...event,id:'open_ev'}}});
[code,r]=await call('stores/'+open,{user:'bob'});
assert.equal(code,200);assert.equal(r.store.role,'reader');assert.equal(r.events.length,0);assert.equal(r.state.items[0].name,'Lamp');
assert.equal((await call('stores/'+open+'/events',{user:'bob',data:{expectedVersion:1,event:{...event,id:'denied'}}}))[0],403);
assert.equal((await call('stores/'+open+'/access',{user:'bob'}))[0],403);
assert.equal((await call('stores/'+open+'/settings',{data:{type:'shared'}}))[0],409);
assert.equal((await call('stores/'+sid+'/settings',{data:{type:'open'}}))[0],409);
[code,r]=await call('search?q=lamp',{user:'bob'});assert.equal(code,200);assert.deepEqual(r.results.map(x=>x.storeId),[open]);
await call('settings',{user:'bob',data:{stores:{[open]:{hidden:true}},showHiddenStores:true}});
assert.equal((await call('search?q=lamp',{user:'bob'}))[1].results.length,0);
assert.equal((await call('bootstrap',{user:'bob'}))[1].settings.showHiddenStores,true);
await call('stores/'+open+'/settings',{data:{archived:true}});
assert(!(await call('search?q=lamp'))[1].results.some(x=>x.storeId===open));
console.log('PASS v2: idempotent per-account provisioning, shared-default isolation, open-store read-only/no-history, conversion safety, searchable access and hidden/archive filtering.');

assert.equal((await call('stores/'+personal+'/settings',{data:{type:'shared'}}))[0],409);
assert.equal((await call('stores/'+shared+'/settings',{data:{type:'private'}}))[0],409);
assert.equal((await call('stores/'+open,{user:'bob'}))[0],404);
console.log('PASS: default store audience locked; archived open store rejects nonmembers; personal and open initial content empty.');
await call('stores/'+open+'/settings',{data:{archived:false}});
const secrets={...after,items:[...after.items,{id:'hidden',name:'Hidden secret',hidden:true,tags:[],attributes:[]},{id:'archive',name:'Archived secret',archived:true,tags:[],attributes:[]}],notes:[{id:'private_note',text:'private note'}],inventory:[{id:'expense_private',total:500,qty:1,mode:'Expense'}],rules:{secret:true},overrides:{secret:true},research:[{private:'draft'}],evidence:[{private:'source'}]};
assert.equal((await call('stores/'+open+'/events',{data:{expectedVersion:1,event:{id:'open_ev2',after:secrets}}}))[0],200);
r=(await call('stores/'+open,{user:'bob'}))[1];
assert.equal(r.state.items.length,1);assert.equal(r.state.notes.length,0);assert.equal(r.state.inventory.length,0);assert.deepEqual(r.state.rules,{});assert.equal(r.events.length,0);assert.deepEqual(r.state.research,[]);assert.equal(r.state.evidence,undefined);
console.log('PASS: open nonmembers cannot obtain hidden/archive content, notes, inventory, policies, research or history.');

// Oracle: one command belongs to one actor and one complete intent, not just its after state.
await call('stores/'+sid+'/settings',{data:{type:'shared'}});
assert.equal((await call('stores/'+sid+'/events',{user:'bob',data:{expectedVersion:0,event}}))[0],409);
assert.equal((await call('stores/'+sid+'/events',{data:{expectedVersion:0,event:{...event,label:'Changed intent'}}}))[0],409);
const malicious={...after,steering:[{id:'fake',status:'applied'}]};
assert.equal((await call('stores/'+sid+'/events',{data:{expectedVersion:2,event:{id:'forged_steer',after:malicious}}}))[0],400);
console.log('PASS: command retry binds actor and complete intent; generic events cannot forge steering.');

// Dedicated steering route oracle: snapshot + audit advance together, same command retries once.
const cmd={commandId:'steer_cmd1',requestId:'req_one',action:'create',targets:[{kind:'item',id:'one'}],text:'Make this more important'};
[code,r]=await call('stores/'+sid+'/steering',{data:{expectedVersion:2,command:cmd}});assert.equal(code,200);assert.equal(r.version,3);assert.equal(r.requestId,'req_one');
[code,r]=await call('stores/'+sid+'/steering',{data:{expectedVersion:2,command:cmd}});assert.equal(code,200);assert.equal(r.duplicate,true);
assert.equal((await call('stores/'+sid+'/steering',{user:'bob',data:{expectedVersion:2,command:cmd}}))[0],409);
const scoped={...after,access:{schemaVersion:1,groups:{},policies:{'item:one':{rules:[{effect:'deny',subject:{type:'user',id:'bob'},actions:['read','write']}]}}}};
// Preserve server-owned steering keys when adding policy.
const full=(await call('stores/'+sid))[1].state;Object.assign(scoped,{steering:full.steering,steeringAudit:full.steeringAudit,steeringReceipts:full.steeringReceipts});
assert.equal((await call('stores/'+sid+'/policy',{data:{expectedVersion:3,commandId:'acl_add',access:scoped.access}}))[0],200);
[code,r]=await call('stores/'+sid,{user:'bob'});assert.equal(code,200);assert.equal(r.state.items.length,0);assert.equal(r.events.length,0);
assert(!(await call('search?q=Lamp',{user:'bob'}))[1].results.some(x=>x.storeId===sid));
assert.equal((await call('stores/'+sid+'/events',{user:'bob',data:{expectedVersion:4,event:{id:'acl_overwrite',after:r.state}}}))[0],403);
console.log('PASS: dedicated steering CAS/retry and scoped API/search/history denial.');
assert.equal((await call('stores/'+sid,{user:'bob'}))[1].snapshotWritable,false);
// Policy edits use a dedicated server-preserving path even when snapshots are read-only.
[code,r]=await call('stores/'+sid+'/policy',{data:{expectedVersion:4,commandId:'policy_clear',access:null}});assert.equal(code,200);assert.equal(r.event,undefined);
assert.equal((await call('stores/'+sid))[1].snapshotWritable,true);
[code,r]=await call('stores/'+sid+'/variants',{data:{expectedVersion:5,commandId:'variant_group',ids:['one'],options:{action:'group',name:'Lighting'}}});assert.equal(code,200);
assert.equal(r.event,undefined);const grouped=(await call('stores/'+sid))[1].state;assert.equal(grouped.items.length,2);assert.equal(grouped.items.find(x=>x.id==='one').parent,grouped.items.find(x=>x.kind==='virtual').id);
[code,r]=await call('stores/'+sid+'/variants',{data:{expectedVersion:5,commandId:'variant_group',ids:['one'],options:{action:'group',name:'Lighting'}}});assert.equal(code,200);assert.equal(r.duplicate,true);
console.log('PASS: policy-only mutation preserves inaccessible state; variant endpoint uses server IDs and idempotency.');
const historyView=(await call('stores/'+sid))[1].events;
assert(historyView.every(e=>!('intent'in e)&&!('requestResult'in e)));
assert.equal((await call('stores/'+sid+'/policy',{user:'bob'}))[0],403);
const beforePolicy=(await call('stores/'+sid+'/policy'))[1];
const denyOwner={schemaVersion:1,groups:{},policies:{'*':{rules:[{effect:'deny',subject:{type:'user',id:'alice'},actions:['read']}]}}};
assert.equal((await call('stores/'+sid+'/policy',{data:{expectedVersion:beforePolicy.version,commandId:'deny_owner',access:denyOwner}}))[0],400);
const scopedAgain={schemaVersion:1,groups:{},policies:{'item:one':{rules:[{effect:'deny',subject:{type:'user',id:'bob'},actions:['read','write']}]}}};
assert.equal((await call('stores/'+sid+'/policy',{data:{expectedVersion:beforePolicy.version,commandId:'scope_again',access:scopedAgain}}))[0],200);
const retryAfterRevoke=(await call('stores/'+sid+'/events',{data:{expectedVersion:0,event}}))[1];
assert.equal(retryAfterRevoke.event,undefined);
const steeringReplay=(await call('stores/'+sid+'/steering',{data:{expectedVersion:2,command:cmd}}))[1];
assert.equal(steeringReplay.event,undefined);assert.equal(steeringReplay.request,undefined);
console.log('PASS: no internal command data in history, scoped retry payload withholding, owner lockout prevented.');
// New records cannot spoof actors or inject non-integer receipt amounts.
const privateNow=(await call('stores/'+personal))[1];
const receiptState={...privateNow.state,inventory:[{id:'receipt_r',mode:'Bought',qty:1,totalMinor:125,total:1.25,allocations:[{categoryId:'Uncategorized',minor:125}],author:'FAKE'}],notes:[{id:'note_r',text:'Hello',author:'FAKE'}]};
const newRecord=(await call('stores/'+personal+'/events',{data:{expectedVersion:privateNow.version,event:{id:'receipt_event',after:receiptState}}}));
assert.equal(newRecord[0],200);assert.equal(newRecord[1].event.after.inventory[0].actorId,'alice');assert.equal(newRecord[1].event.after.notes[0].author,'Alice');
const invalidReceipt={...newRecord[1].event.after,inventory:[...newRecord[1].event.after.inventory,{id:'receipt_invalid',mode:'Bought',qty:1,totalMinor:1.2}]};
assert.equal((await call('stores/'+personal+'/events',{data:{expectedVersion:1,event:{id:'invalid_receipt_event',after:invalidReceipt}}}))[0],400);
assert.equal((await call('stores/'+personal+'/events',{data:{expectedVersion:1,event:{id:'policy_bypass',after:{...newRecord[1].event.after,access:denyOwner}}}}))[0],403);
console.log('PASS: inventory validation, authoritative authorship and generic policy bypass rejected.');
// Server reads authoritative target snapshots and persists compensating events.
const undoBody={expectedVersion:1,commandId:'undo_receipt',action:'undo',targetEventId:'receipt_event'};
[code,r]=await call('stores/'+personal+'/history',{data:undoBody});assert.equal(code,200);assert.equal(r.version,2);assert.equal(r.event,undefined);
assert.equal((await call('stores/'+personal))[1].state.inventory.length,0);
assert.equal((await call('stores/'+personal+'/history',{data:undoBody}))[1].duplicate,true);
assert.equal((await call('stores/'+personal+'/history',{data:{...undoBody,expectedVersion:2,commandId:'undo_again'}}))[0],409);
[code,r]=await call('stores/'+personal+'/history',{data:{expectedVersion:2,commandId:'redo_receipt',action:'redo',targetEventId:'receipt_event'}});assert.equal(code,200);
assert.equal((await call('stores/'+personal))[1].state.inventory[0].id,'receipt_r');
assert.equal((await call('stores/'+personal+'/history',{data:{expectedVersion:3,commandId:'cross_store_undo',action:'undo',targetEventId:'variant_group'}}))[0],404);
console.log('PASS: authoritative history endpoint, retained IDs, single undo/redo and cross-store denial.');
const inventoryBase=(await call('stores/'+personal))[1];
const withNullableAllocations=structuredClone(inventoryBase.state);withNullableAllocations.inventory.push({id:'receipt_null',mode:'Bought',qty:1,total:1,totalMinor:100,allocations:null});
assert.equal((await call('stores/'+personal+'/events',{data:{expectedVersion:inventoryBase.version,event:{id:'null_allocations_ok',after:withNullableAllocations}}}))[0],200);
const brokenAllocations=structuredClone(withNullableAllocations);brokenAllocations.inventory.push({id:'receipt_broken',mode:'Bought',qty:1,totalMinor:100,allocations:[null]});
assert.equal((await call('stores/'+personal+'/events',{data:{expectedVersion:inventoryBase.version+1,event:{id:'null_allocation_element',after:brokenAllocations}}}))[0],400);
console.log('PASS: nullable allocation collection accepted; malformed elements rejected with 400.');
const restricted=(await call('stores/'+sid))[1];
assert.equal((await call('stores/'+sid+'/variants',{data:{expectedVersion:restricted.version,commandId:'acl_variant',ids:['one'],options:{action:'group',name:'Unsafe family'}}}))[0],403);
console.log('PASS: scoped variant commands fail closed for administrators as well as editors.');
{const lid=(await call('stores',{data:{name:'L1',type:'private',initialState:state}}))[1].store.id,base=(await call('stores/'+lid))[1],note={id:'note_l1',targets:[],text:'hi',part:'General',pref:'',at:'2026-01-01T00:00:00Z',author:'Mallory',actorId:'mallory',device:'mallory'};
 [code,r]=await call('stores/'+lid+'/events',{data:{expectedVersion:base.version,event:{id:'ev_l1',label:'Note',device:'mallory',actorId:'mallory',principal:{id:'mallory'},after:{...base.state,notes:[note]}}}});
 assert.equal(code,200);assert.equal(r.event.actorId,'alice');assert.equal(r.event.device,'');
 const stored=(await call('stores/'+lid))[1].state.notes.find(x=>x.id==='note_l1');assert.equal(stored.actorId,'alice');assert.equal(stored.device,'');assert.notEqual(stored.author,'Mallory');
 const uuid=crypto.randomUUID();[code,r]=await call('stores/'+lid+'/events',{data:{expectedVersion:base.version+1,event:{id:'ev_l1b',label:'Note',device:uuid,after:{...base.state,notes:[note,{...note,id:'note_l1b',device:uuid}]}}}});
 assert.equal(code,200);assert.equal(r.event.device,uuid);assert.equal((await call('stores/'+lid))[1].state.notes.find(x=>x.id==='note_l1b').device,uuid);
 const kept=(await call('stores/'+lid))[1].state.notes.find(x=>x.id==='note_l1');assert.equal(kept.actorId,'alice');assert.equal(kept.author,stored.author);assert.equal(kept.device,'');
 assert.equal((await call('stores/'+lid,{user:'bob',headers:{'x-bedaway-actor':'alice'}}))[0],404);}
console.log('PASS: principal is the gateway account; body actor fields and non-UUID installation IDs are dropped.');
{const xid=(await call('stores',{data:{name:'Expiry',type:'shared',initialState:state}}))[1].store.id;
 const made=(await call('stores/'+xid+'/invites',{data:{email:'erin@example.com',role:'reader'}}))[1].invitation;
 assert.equal(Date.parse(made.expiresAt)-Date.now()>13*86400000,true);
 assert.equal((await call('bootstrap',{user:'erin'}))[1].invitations.length,1);
 sql.prepare('UPDATE invitations SET created_at=? WHERE id=?').run(new Date(Date.now()-15*86400000).toISOString(),made.id);
 assert.equal((await call('bootstrap',{user:'erin'}))[1].invitations.length,0);
 const [expiredCode,expired]=await call('invites/'+made.id+'/respond',{user:'erin',data:{action:'accept'}});
 assert.equal(expiredCode,409);assert.equal(expired.status,'expired');assert.equal((await call('stores/'+xid,{user:'erin'}))[0],404);
 assert.equal((await call('stores/'+xid+'/access'))[1].invitations.find(x=>x.id===made.id).status,'expired');
 const again=(await call('stores/'+xid+'/invites',{data:{email:'erin@example.com',role:'reader'}}))[1].invitation;assert.notEqual(again.id,made.id);
 assert.equal((await call('invites/'+again.id+'/respond',{user:'erin',data:{action:'accept'}}))[0],200);assert.equal((await call('stores/'+xid,{user:'erin'}))[0],200);}
console.log('PASS: invitations expire, replays of accepted or expired invitations fail closed, and a fresh invitation replaces an expired one.');

// Oracle: rejecting an authoritative malformed legacy event changes no store row or event receipt.
{
 const hid=(await call('stores',{data:{name:'History bounds',type:'private',initialState:state}}))[1].store.id;
 assert.equal((await call('stores/'+hid+'/events',{data:{expectedVersion:0,event:{id:'bounds_original',after:{...state,rules:{count:1}}}}}))[0],200);
 const original=JSON.parse(sql.prepare('SELECT payload_json FROM events WHERE id=?').get('bounds_original').payload_json);
 let deep=null;for(let i=0;i<128;i++)deep={child:deep};
 const wide={values:Array(100000).fill(null)};
 const snapshots=[deep,wide,{s:'x'.repeat(4*1024*1024)},null,[]];
 const inventory=()=>({store:sql.prepare('SELECT * FROM stores WHERE id=?').get(hid),events:sql.prepare('SELECT * FROM events WHERE store_id=? ORDER BY version').all(hid)});
 for(let i=0;i<snapshots.length;i++){
  sql.prepare('UPDATE events SET payload_json=? WHERE id=?').run(JSON.stringify({...original,before:snapshots[i],after:snapshots[i]}),'bounds_original');
  const before=inventory();
  const [status,result]=await call('stores/'+hid+'/history',{data:{expectedVersion:1,commandId:'bounds_rejected_'+i,action:'undo',targetEventId:'bounds_original'}});
  assert.equal(status,409);assert.match(result.error,/^Invalid historical snapshot/);
  assert.deepEqual(inventory(),before,'rejection preserves store revision, snapshot, timestamp and all immutable event rows');
 }
 sql.prepare('UPDATE events SET payload_json=? WHERE id=?').run(JSON.stringify(original),'bounds_original');
 // Legacy event without a schema tag remains replayable; the same command retry is still idempotent.
 const undo={expectedVersion:1,commandId:'bounds_legacy_undo',action:'undo',targetEventId:'bounds_original'};
 assert.equal((await call('stores/'+hid+'/history',{data:undo}))[0],200);
 assert.equal((await call('stores/'+hid+'/history',{data:undo}))[1].duplicate,true);
 assert.deepEqual((await call('stores/'+hid))[1].state,state);
}
console.log('PASS: invalid authoritative history rejects atomically; valid legacy history and retry remain compatible.');
{
 const hid=(await call('stores',{data:{name:'Editor malformed access',type:'shared',initialState:state}}))[1].store.id;
 sql.prepare("INSERT INTO memberships(store_id,user_id,email,role,created_at) VALUES(?,?,?,?,?)").run(hid,'bob','bob@example.com','editor',new Date().toISOString());
 assert.equal((await call('stores/'+hid+'/events',{data:{expectedVersion:0,event:{id:'deep_access_original',after:{...state,rules:{count:1}}}}}))[0],200);
 // JSON.parse can read this stored shape; the former editor snapshot gate recursively stringified access before history bounds ran.
 const deeplyNested='{"x":'.repeat(10000)+'null'+'}'.repeat(10000);
 const stateJson=JSON.stringify({...state,access:{schemaVersion:1,groups:{},policies:{}}}).replace('"policies":{}','"policies":{},"malformed":'+deeplyNested);
 sql.prepare('UPDATE stores SET state_json=? WHERE id=?').run(stateJson,hid);
 const before={store:sql.prepare('SELECT * FROM stores WHERE id=?').get(hid),events:sql.prepare('SELECT * FROM events WHERE store_id=? ORDER BY version').all(hid)};
 const [status,result]=await call('stores/'+hid+'/history',{user:'bob',data:{expectedVersion:1,commandId:'deep_access_reject',action:'undo',targetEventId:'deep_access_original'}});
 assert.equal(status,409);assert.match(result.error,/^Invalid historical snapshot/);
 assert.deepEqual({store:sql.prepare('SELECT * FROM stores WHERE id=?').get(hid),events:sql.prepare('SELECT * FROM events WHERE store_id=? ORDER BY version').all(hid)},before);
}
console.log('PASS: non-admin history bounds malformed deeply nested access before snapshot mutation comparison.');
