import test from 'node:test'
import assert from 'node:assert/strict'
import {sample, encodePage,decodePage, decodeReplay, history, recentScene, memoryPages, pageName, privatePage, uploadOne} from './history.mjs'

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

const recorded={tapWalk:true,showPad:'off',leftHanded:true,controlSize:'large',cameraZoom:.8,runMode:'edge',fullScreen:false}
const chair={x:-28,y:5}

test('Replay model oracle • every page split preserves seat and controls during backward seeks',()=>{
  const input=[
    ['settings',{...recorded,kind:'private',mode:'private'}],
    ['pose',{emote:'sit',seat:{...chair,name:'private'}}],
    ['chat',{text:'private',seed:123,showPad:'on'}],
    ['settings',{runMode:'toggle',showPad:'private'}],
    ['pose',{emote:''}],
    ['settings',{tapWalk:false,showPad:'on'}],
  ]
  const events=input.map(([kind,data],i)=>sample(kind,data,p,i+1,1000+i,true))
  assert.doesNotMatch(JSON.stringify(events),/private|seed/)
  const expected=input.map((_,i)=>({
    controls:{...recorded,...(i>=3?{runMode:'toggle'}:{}),...(i>=5?{tapWalk:false,showPad:'on'}:{})},
    seat:i>=1&&i<4?chair:null
  }))
  for(let start=0;start<events.length;start++){
    const bytes=encodePage({run:'guest',events:events.slice(start),initial:expected[start-1]})
    const restored=decodeReplay(bytes,pageName('guest',events.slice(start)))
    for(let i=events.length-1;i>=start;i--){
      const frame=restored.frames[i-start]
      assert.deepEqual(frame,expected[i])
      assert.equal(restored.events[i-start].x,p.x)
      assert.equal(restored.events[i-start].y,p.y)
    }
  }
})

test('Untrusted restore oracle • no out-of-range cushion, unrelated text or invalid preference crosses a frame boundary',()=>{
  const events=[sample('chat',{text:'secret'},p,1,123,true),{...sample('pose',{emote:'sit'},p,2,124,true),seatX:1e12,seatY:10}]
  const bytes=encodePage({run:'bad',events,initial:{controls:{runMode:'secret',cameraZoom:9,extra:'secret'},seat:{x:null,y:0}}})
  assert.deepEqual(decodeReplay(bytes,pageName('bad',events)).frames,[{controls:{},seat:null},{controls:{},seat:null}])
  const scene=recentScene()
  const me={...p,emote:'sit',seat:{...chair,token:'secret'}}
  scene.capture(0,me,[{...me,x:4,text:'secret'}],true,{...recorded,owner:'secret'})
  me.seat.x=99
  const [frame]=scene.read(10)
  assert.deepEqual(frame.controls,recorded)
  assert.deepEqual(frame.actors.map(a=>[a.x,a.seat]),[[p.x,chair],[4,chair]])
  assert.doesNotMatch(JSON.stringify(frame),/secret|private|u-2222/)
  assert.deepEqual(scene.read(60001),[])
})

function journalUI(t,sessionOwner=actor){
  const originals=['document','location','window','fetch','indexedDB'].map(k=>[k,Object.getOwnPropertyDescriptor(globalThis,k)])
  let h
  t.after(async()=>{
    try{await h?.stop()}finally{
      for(const [k,d] of originals){if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]}
    }
  })
  const calls=[],avatars=[],rects=[],opens=[]
  const ctx={beginPath(){},fill(){},arc(){},clearRect(){},fillRect(){},moveTo(){},lineTo(){},stroke(){},
    save(){},restore(){},ellipse(){},translate(){},fillText(){},strokeRect(...args){rects.push(args)}}
  const element=tag=>({
    tag,textContent:'',style:{},children:[],setAttribute(){},getContext:()=>ctx,
    append(...nodes){this.children.push(...nodes)},replaceChildren(...nodes){this.children=nodes},
    get childElementCount(){return this.children.length},
  })
  const panel=element('section')
  const all=(root=panel)=>[root,...root.children.flatMap(c=>all(c))]
  const find=text=>all().find(n=>n.tag==='button'&&n.textContent===text)
  const labels=()=>all().map(el=>el.textContent).join(' ')
  globalThis.location={search:''}
  globalThis.window={}
  globalThis.window.parent=globalThis.window
  globalThis.document={hidden:false,createElement:element,addEventListener(){},removeEventListener(){}}
  globalThis.indexedDB={open(name){opens.push(name);throw Error('memory fixture')}}
  const events=[sample('settings',recorded,p,1,111,true),sample('pose',{emote:'sit',seat:chair},p,2,155,true)]
  const bytes=encodePage({run:'saved',events})
  const item={name:pageName('saved',events),size:bytes.length,updated:5000,rev:'r1'}
  globalThis.fetch=async(path,opts)=>{
    if(path==='/try/store/save-session')return Response.json({account:sessionOwner})
    const cmd=JSON.parse(decodeURIComponent(opts.headers['x-id-save']))
    calls.push(cmd)
    if(cmd.op==='list')return Response.json({items:[item]})
    if(cmd.op==='read')return new Response(bytes)
    throw Error('Unexpected write')
  }
  let id=actor,onClose
  h=history({
    player:{...p},owner:()=>id,online:()=>true,local:(k,v)=>v,
    say(){},panel:()=>{onClose?.();panel.replaceChildren();return panel},onClose:fn=>{onClose=fn},
    avatar:(c,a)=>avatars.push(a),objects:[],room:()=>'Reception',
  })
  h.log('start',{})
  async function show(){
    await h.flush()
    h.show()
    for(let n=0;n<50&&!find('Clear local journal');n++)await new Promise(r=>setImmediate(r))
    await new Promise(r=>setImmediate(r))
  }
  return {h,show,calls,avatars,rects,opens,find,labels,change:()=>{id='guest'}}
}

test('Private playback oracle • named revision reads restore controls and seating without writing or changing live state',async t=>{
  const ui=journalUI(t)
  await ui.show()
  await ui.find('Private archive').onclick()
  await ui.find(new Date(5000).toLocaleString()).onclick()
  assert.match(ui.labels(),/Camera Wide/)
  assert.equal(ui.rects.length,0)
  await ui.find('Next event').onclick()
  assert.equal(ui.rects.length,1)
  assert.match(ui.labels(),/Seated/)
  assert.deepEqual(ui.calls.map(c=>[c.op,c.owner,c.rev]),[['list',actor,undefined],['read',actor,'r1']])
  ui.change()
  await ui.find('Next event').onclick()
  assert.doesNotMatch(ui.labels(),/Seated|Camera Wide/)
  assert.match(ui.labels(),/Account changed/)
})

test('Page rollover oracle • standing anchor and preferences survive local flush, nearby poses replay at their cushions',async t=>{
  const ui=journalUI(t)
  ui.h.log('settings',recorded)
  ui.h.log('pose',{emote:'sit',seat:chair})
  await ui.h.flush()
  ui.h.log('chat',{text:'secret'})
  const me={...p,emote:'sit',seat:chair}
  ui.h.capture(performance.now(),me,[{...me,seat:{x:4,y:10}}],true)
  await ui.show()
  assert.match(ui.labels(),/Camera Wide/)
  assert.match(ui.labels(),/Seated/)
  await ui.find('Around me').onclick()
  assert.deepEqual(ui.avatars.map(a=>[a.id,a.x,a.y]),[['self',chair.x,chair.y],['neighbor',4,10]])
  assert.match(ui.labels(),/Tap walking on/)
  assert.doesNotMatch(ui.labels(),/secret|private|u-2222/)
  assert.deepEqual(ui.calls,[])
  ui.change()
  ui.find('Next frame').onclick()
  assert.match(ui.labels(),/Account changed/)
  assert.equal(ui.avatars.length,2)
})

test('Session mismatch oracle • the second account never opens a database or exposes an archive',async t=>{
  const ui=journalUI(t,'u-'+'7'.repeat(64))
  ui.h.log('settings',recorded)
  await ui.show()
  assert.equal(ui.find('Private archive'),undefined)
  assert.equal(ui.find('Back up new routes privately'),undefined)
  assert.match(ui.labels(),/Could not confirm this profile/)
  assert.deepEqual(ui.opens,[])
  assert.deepEqual(ui.calls,[])
})
