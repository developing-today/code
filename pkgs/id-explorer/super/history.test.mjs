import test from 'node:test'
import assert from 'node:assert/strict'
import {sample, encodePage,decodePage, memoryPages, pageName, privatePage, uploadOne} from './history.mjs'

const actor = 'u-'+'2'.repeat(64)
const p = {x:-12,y:19,id:actor,name:'private'}
const fixture = (count=10) => ({
  run:'player-session',
  events:Array.from({length:count},(_,i)=>sample(['start','step','play','input','pause','resume','restart','pose','chat','end'][i%10],
    {x:i,y:20-i,game:'orbit',action:'jump',key:'secret',token:'secret',text:'private'},p,i+1,10000+i,i%2===0))
})

test('Allowlist oracle • no ambient identity, keyboard text, credentials or chat body',()=>{
  const {events}=fixture()
  assert.deepEqual(events[8],{type:'chat',seq:9,at:10008,offline:false,x:8,y:12})
  assert.equal(events[1].offline,true)
  assert.equal(events[1].type,'step')
  assert.equal(events[2].type,'play')
  assert.equal(events[3].action,'jump')
  assert.doesNotMatch(JSON.stringify(events),/secret|private|u-2222/)
  assert.deepEqual(sample('pose',{},p,1,100,false),{type:'pose',seq:1,at:100,offline:true,x:p.x,y:p.y})
  assert.deepEqual(sample('input',{action:'stick',x:0.25,y:-1},p,2,110,true),
    {type:'input',action:'stick',seq:2,at:110,offline:false,x:p.x,y:p.y,dx:0.25,dy:-1})
  assert.equal(sample('settings',{key:'audio',value:false},p,3,120,true).enabled,false)
  assert.equal(sample('input',{phase:'down',key:'w'},p,4,130,true).control,'w')
  assert.equal(sample('input',{phase:'down',key:'secret'},p,5,140,true).control,undefined)
})

test('Order and integrity oracle • round trip every page size and reject mismatched cursor, sequence and cap',()=>{
  for(let n=1;n<=128;n++){
    const data=fixture(n)
    const name=pageName(data.run,data.events)
    const bytes=encodePage(data)
    assert.deepEqual(decodePage(bytes,name),data.events)
    assert.throws(()=>decodePage(bytes,name+'0'))
    data.events[n-1].seq++
    assert.throws(()=>decodePage(encodePage(data),name))
  }
  const over=fixture(129)
  assert.throws(()=>decodePage(encodePage(over),pageName(over.run,over.events)))
  assert.throws(()=>decodePage(new Uint8Array(524289),''))
})

test('Graph topology oracle • each page has one run edge and two indexed properties',()=>{
  // Inspect descriptors before serializing. The actual digest codec belongs
  // to graph/pack.mjs and runs in the Launchpad bundle.
  let n=0, state
  const graph={digest:()=>String(++n),descriptor:()=>String(++n),
    pack:(s,full)=>{state=s;assert.equal(full,true);return new Uint8Array([1])},
    unpack:()=>state}
  const data=fixture()
  const bytes=encodePage(data,graph)
  const all=[...state.objects.values()]
  assert.equal(state.blobs.size,2)
  assert.equal(all.length,5)
  const link=all.find(o=>o.kind==='link')
  assert.equal(state.objects.get(link.from).label,'super-run')
  assert.equal(state.objects.get(link.to).label,'super-page')
  assert.deepEqual(all.filter(o=>o.kind==='property').map(o=>[o.key,o.value]),[['first',1],['offline',true]])
  assert.deepEqual(decodePage(bytes,pageName(data.run,data.events),graph),data.events)
})

test('FIFO model oracle • 1000 appends yield only the most recent 256 keys in reverse key order',()=>{
  const db=memoryPages()
  for(let n=0;n<1000;n++)assert.equal(db.add({pending:1}),n<256?undefined:1)
  let key
  for(let n=1000;n>744;n--){
    key=db.read(key).key
    assert.equal(key,n)
  }
  assert.equal(db.read(key),undefined)
  db.clear()
  assert.equal(db.read(),undefined)
  assert.equal(db.pending(),undefined)
})

test('Private receipt oracle • changed actor, stale revision, quota and malformed responses never clear the outbox',async()=>{
  const data=fixture(),name=pageName(data.run,data.events)
  const db=memoryPages()
  db.add({name,bytes:encodePage(data),pending:1})
  let calls=0
  const send=async(path,opts)=>{
    calls++
    assert.equal(path,'/try/store/saves')
    assert.equal(opts.mode,'same-origin')
    assert.equal(opts.redirect,'error')
    const command=JSON.parse(decodeURIComponent(opts.headers['x-id-save']))
    assert.deepEqual(command,{op:'write',base:null,name,owner:actor,kind:'app'})
    assert.deepEqual(decodePage(opts.body,name),data.events)
    return Response.json({item:{name,rev:'received'}})
  }
  await assert.rejects(uploadOne(db,'guest',send))
  for(const status of [401,403,409,413,503,200]) {
    await assert.rejects(uploadOne(db,actor,async()=>Response.json({},{status})))
    assert.equal(db.pending().key,1)
  }
  assert.equal(calls,0)
  assert.equal(await uploadOne(db,actor,send),true)
  assert.equal(await uploadOne(db,actor,send),false)
  assert.equal(calls,1)
  await privatePage(actor,{op:'write',base:null,name,owner:'other',kind:'sprite'},encodePage(data),send)
  assert.equal(calls,2)
})

test('Retention & stats oracle (S5.18) • configure maxPages and retentionDays without key-gap leaks and report accurate usage',()=>{
  const db=memoryPages(10,7)
  const now=1800000000000
  const bytes=new Uint8Array(128)
  db.add({name:'old',bytes,at:now-8*86400000,pending:1})
  db.add({name:'fresh1',bytes,at:now-1000,pending:1})
  db.add({name:'fresh2',bytes,at:now,pending:0})
  // Aged row (>7d) pruned automatically even below maxPages
  assert.deepEqual(db.stats(),{count:2,bytes:256,pendingCount:1})
  // Lowering cap prunes oldest remaining page
  assert.equal(db.configure(1,7),1)
  assert.deepEqual(db.stats(),{count:1,bytes:128,pendingCount:0})
  assert.equal(sample('settings',{key:'retention',value:14},p,1,now,true).kind,'retention')
  assert.equal(sample('settings',{key:'retention',value:14},p,1,now,true).ms,14)
  // Out-of-order clock jump: fresh row 0 must not block pruning aged row 1
  const origNow=Date.now
  Date.now=()=>now
  try{
    const skewed=memoryPages(10,1)
    skewed.add({name:'fresh',bytes,at:now,pending:0})
    skewed.add({name:'aged-after-fresh',bytes,at:now-2*86400000,pending:1})
    skewed.configure(10,1)
    assert.deepEqual(skewed.stats(),{count:1,bytes:128,pendingCount:0})
  }finally{Date.now=origNow}
  // NaN configure() must preserve existing finite cap instead of disabling pruning
  const guarded=memoryPages(2,7)
  guarded.add({name:'a',bytes,at:now,pending:0})
  guarded.add({name:'b',bytes,at:now,pending:0})
  guarded.configure(NaN,NaN)
  guarded.add({name:'c',bytes,at:now,pending:0})
  assert.equal(guarded.stats().count,2)
})

test('R3 sameOwner() post-render UI fence & whitespace retention oracle (S5.18)',async t=>{
  const {history}=await import('./history.mjs')
  const makeEl=tag=>({
    tag,textContent:'',value:'',style:{},children:[],onclick:null,disabled:false,
    append(...nodes){this.children.push(...nodes)},
    replaceChildren(...nodes){this.children=nodes},
    setAttribute(){},remove(){},get childElementCount(){return this.children.length},
  })
  const origDoc=globalThis.document
  const origLoc=globalThis.location
  const origWin=globalThis.window
  const origFetch=globalThis.fetch
  const origIDB=globalThis.indexedDB
  const panel=makeEl('section')
  globalThis.document={hidden:false,createElement:makeEl,addEventListener(){},removeEventListener(){}}
  globalThis.location={search:''}
  globalThis.window={parent:null}
  globalThis.window.parent=globalThis.window
  globalThis.fetch=async()=>Response.json({account:actor})
  globalThis.indexedDB=undefined
  t.after(()=>{
    globalThis.document=origDoc;globalThis.location=origLoc;globalThis.window=origWin
    globalThis.fetch=origFetch;globalThis.indexedDB=origIDB
  })
  let currentOwner=actor
  const saved=new Map([['room.v1',{keep:true}],['history-cloud-'+actor,true]])
  const h=history({
    owner:()=>currentOwner,online:()=>false,player:{x:0,y:0},say(){},onClose(){},
    panel:()=>{panel.replaceChildren();return panel},
    local:(k,d)=>saved.has(k)?saved.get(k):d,
    save:(k,v)=>saved.set(k,v),
  })
  try{
    h.show()
    await new Promise(r=>setTimeout(r,20))
    const findBtn=text=>{
      const stack=[panel]
      while(stack.length){
        const n=stack.shift()
        if(n.tag==='button'&&n.textContent===text)return n
        stack.push(...(n.children??[]))
      }
      return null
    }
    const findInput=()=>panel.children[1].children.filter(c=>c.tag==='input')
    const [retDays,retPages]=findInput()
    retDays.value='   '
    retPages.value='   '
    await findBtn('Save retention').onclick()
    assert.deepEqual(saved.get('history-retention-'+actor),{maxPages:256,retentionDays:30})
    // Flip owner AFTER render -> all destructive post-render buttons refuse mutation
    currentOwner='guest'
    const clearBtn=findBtn('Clear local cache & journal')
    await clearBtn.onclick()
    await clearBtn.onclick()
    assert.deepEqual(saved.get('room.v1'),{keep:true})
    assert.equal(saved.get('history-cloud-'+actor),true)
  }finally{await h.stop()}
})
