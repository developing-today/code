import test from 'node:test'
import assert from 'node:assert/strict'
import {tubeFrame,readStop,stationPoint,machine,address,directory,warehouse,replayTrip,WAREHOUSE_W,WAREHOUSE_H,ENTRY_IRIS_OFFSET,INTERSECTION_DROP_DX,INTERSECTION_DROP_DY,PIPE_HEADER_OFFSET,PIPE_GLASS_W,PIPE_RAIL_OFFSET,PIPE_RAIL_W,PIPE_ELBOW_R,PIPE_ELBOW_OUTER_R,PIPE_ELBOW_INNER_R,dot,routeTrip,fitLabel,drawWarehouseItem,matchesWarehouseQuery} from './tube.mjs'

function model() {
  const player={x:0,y:0}, catalog=Array.from({length:4100},(_,i)=>({title:'Game '+i,id:'g'+i}))
  const messages=[],events=[]
  let online=true, data, onClose
  const ctx=new Proxy({},{get:()=>()=>{}})
  const [X,Y,star,copy,go]=Array.from({length:5},()=>({}))
  const form={elements:[X,Y,star,copy,go]}
  const slots={div:{},canvas:{getContext:()=>ctx},form,aside:{children:[{},{}]},'[type=search]':{value:''},nav:{rows:[],append(button){this.rows.push(button)},replaceChildren(){this.rows=[]}}}
  const api={
    player,catalog,people:()=>[],online:()=>online,local:(k,f)=>data??f,save:(k,v)=>{data=v},
    panel:()=>({querySelector:s=>slots[s.slice(9)]}),onClose:fn=>{onClose=fn},close:()=>onClose?.(),
    say:m=>messages.push(m),sound:()=>{},transit:v=>events.push(v),launch:g=>messages.push(g.id)
  }
  const floor=warehouse(api)
  const station=kind=>floor.objects(player.x,player.y).find(v=>v.kind===kind)
  const press=kind=>floor.act(station(kind))
  const submit=(x,y)=>{ X.value=x;Y.value=y;form.onsubmit({preventDefault(){}}) }
  const advance=(n,dir={})=>{ for(let i=0;i<n;i++) floor.step(1/60,dir) }
  return {floor,player,catalog,messages,events,station,press,submit,advance,slots,star,api,disconnect:()=>{online=false}}
}

test('Address oracle rejects missing irises, fractions, negative and overflowing coordinates',()=>{
  for(const bad of [-1,'-12','',0.5,'3e2',NaN,Infinity,2**31,' 5']) assert.equal(address(0,bad),null)
  assert.equal(address(7,11),null)
  assert.deepEqual(address('003','14'),{x:3,y:14})
  assert.equal(address(2**31-1,0).x,2**31-1)
})

test('Canonical search oracle finds each primary cabinet at its published stop with clear boundaries',()=>{
  const {floor,catalog}=model()
  for(let i=0;i<catalog.length;i+=24) {
    const p=directory(i)
    const all=floor.objects(p.x*WAREHOUSE_W,-p.y*WAREHOUSE_H)
    const games=all.filter(o=>o.primary)
    assert.deepEqual(games.map(o=>o.game),catalog.slice(i,i+24))
    assert.ok(all.some(o=>o.kind==='iris'))
    assert.equal(all.some(o=>o.kind==='tube'),p.x%4===0&&p.y%4===0)
    for(const o of all) {
      assert.ok(o.y+o.h/2<220)
      if(o.solid) assert.ok(Math.abs(o.x-p.x*WAREHOUSE_W)-o.w/2>=80)
    }
  }
  const far=floor.objects((2**31-1)*WAREHOUSE_W,0)
  assert.equal(far.filter(o=>o.game).length,0,'out-of-range station must not spawn duplicate cabinets')
})

test('Interaction oracle launches a real catalogue item and enforces maintenance',()=>{
  const {press,disconnect,messages}=model()
  press('cabinet');press('tube')
  assert.deepEqual(messages,['g0'])
  disconnect();press('tube')
  assert.deepEqual(messages,['g0','Maintenance'])
})

test('spectator replay oracle • independent clocks reproduce launch, crossing, tunnel and return',t=>{
  const saved=globalThis.document
  if(!saved)globalThis.document={createElement:()=>({})}
  const {api,player,press,submit,advance,floor}=model()
  t.after(()=>{api.close();if(!saved)delete globalThis.document})
  press('tube');press('tube');press('tube')
  submit(1,0)
  const rider={x:0,y:0,trip:[10000,0,0,WAREHOUSE_W,0,0]}
  advance(121) // Initial frame completes the zero-length approach.
  const crossing=replayTrip(rider,12000)
  assert.ok(Math.abs(player.x-crossing.x)<.001&&Math.abs(player.y-crossing.y)<.001)
  assert.equal(crossing.ride.from.kind,'tube')
  assert.equal(crossing.ride.to.kind,'iris')
  assert.equal(replayTrip(rider,12000,true).x,0)
  assert.equal(replayTrip(rider,14500,true).x,WAREHOUSE_W)
  const ctx=new Proxy({},{get:()=>()=>{}})
  let drawn=0
  floor.drawRemote(ctx,crossing,()=>drawn++)
  assert.equal(drawn,1)
  floor.drawRemote(ctx,replayTrip(rider,13800),()=>drawn++)
  assert.equal(drawn,1,'underground stretch hides the passenger')
  const end=replayTrip(rider,15300)
  assert.equal(end.x,WAREHOUSE_W)
  assert.equal(end.ride,null)
  const back=replayTrip({x:WAREHOUSE_W,y:0,trip:[16000,WAREHOUSE_W,0,0,0,1]},18000)
  assert.equal(back.ride.from.kind,'iris')
  const inverse=replayTrip(rider,13100)
  assert.ok(Math.abs(back.x-inverse.x)<.001&&Math.abs(back.y-inverse.y)<.001)
  assert.equal(rider.x,0,'render samples leave the accepted anchor unchanged')
})

test('Journey oracle covers initialization, warning once, registered returns, cancellation and disconnect',t=>{
  const saved=globalThis.document
  if(!saved) globalThis.document={createElement:()=>({})}
  const {api,player,press,slots,submit,advance,star,messages,events,disconnect,floor}=model()
  t.after(()=>{api.close(); if(!saved) delete globalThis.document})
  press('tube');press('tube');press('tube')
  assert.equal(slots.div.textContent,'INITIALIZED')
  submit(-1,0)
  assert.equal(slots.div.textContent,'NOT FOUND')
  submit(104,0)
  assert.equal(slots.aside.hidden,false)
  slots.aside.children[1].onclick()
  star.onclick()
  submit(104,0)
  assert.equal(messages.at(-1),'Alrighty')
  advance(340)
  assert.deepEqual(player,{x:104*WAREHOUSE_W-ENTRY_IRIS_OFFSET,y:0})
  press('iris');submit(4,0)
  assert.equal(slots.div.textContent,'NOT FOUND')
  submit(0,0);advance(340)
  assert.equal(player.x,0)
  assert.deepEqual(events.map(e=>e.phase),['start','finish','start','finish'])
  assert.equal(events.at(-1).returning,true)
  press('tube')
  assert.ok(!slots.form.hidden&&slots.canvas.hidden)
  assert.equal(slots.nav.rows.length,1)
  slots.nav.rows[0].onclick()
  assert.equal(floor.riding(),true)
  floor.cancel()
  player.x=70;player.y=72
  press('terminal')
  assert.equal(slots.div.textContent,'WELCOME')
  submit(1,0);advance(20,{x:1,y:1})
  assert.equal(floor.riding(),false)
  assert.equal(events.at(-1).phase,'cancel')
  player.x=70;player.y=72
  press('terminal');submit(2,0)
  for(const x of [1,-1,1])advance(1,{x,y:0})
  assert.equal(floor.riding(),false)
  player.x=4*WAREHOUSE_W+68
  press('terminal')
  assert.equal(slots.div.textContent,'REGISTERED')
  const before={...player}
  submit(9,2);advance(150);disconnect();advance(1)
  assert.deepEqual(player,before)
  assert.equal(messages.at(-1),'Maintenance')
})

test('Cabinet variants • fixed deals repeat and never mutate primary launches, other apps or override routes',()=>{
  const p={x:2,y:0}
  const base={id:'asteroids',title:'Asteroids',launch:'/try/player/?app=asteroids'}
  const variant=machine(base,p,3)
  assert.ok(variant.seed>0)
  assert.equal(variant.launch,base.launch+'&seed='+variant.seed)
  assert.deepEqual(machine(base,p,3),variant)
  assert.equal(base.title,'Asteroids')
  assert.equal(machine({id:'rally'},p,3).seed,variant.seed)
  assert.ok(machine({id:'lanterns'},p,3).mirror)
  for(const item of [{id:'notes',launch:'/try/player/?app=notes'},{...base,launch:base.launch+'&seed=44'},
    {...base,launch:base.launch+'&peer=example'},{...base,launch:'/try/player/?app=timer'}])assert.equal(machine(item,p,3),item)
})

import {readFileSync} from 'node:fs'
import {smooshScale,rideStage} from './tube.mjs'

function rng(seed) {
  let a=seed>>>0
  return ()=>{
    a=(a+0x6d2b79f5)>>>0
    let t=Math.imul(a^a>>>15,1|a)
    t=(t+Math.imul(t^t>>>7,61|t))^t
    return ((t^t>>>14)>>>0)/4294967296
  }
}

test('ORA-TUBE-ADDR • S12.26 signed integer grammar, -0 normalization and 2-digit visual input window',()=>{
  assert.deepEqual(address('-0','0'),{x:0,y:0})
  assert.equal(Object.is(address('-0','-0').x,0),true)
  assert.equal(Object.is(address('-0','-0').y,0),true)
  assert.equal(address('-99999999999999','0'),null)
  assert.equal(address('99999999999999','0'),null)
  const rand=rng(0x70be0001)
  for(let i=0;i<500;i++){
    const pick=i%5
    if(pick===0){
      const x=Math.floor(rand()*2147483647),y=Math.floor(rand()*2147483647)
      const res=address(String(x),String(y))
      if(x%4===3&&y%4===3) assert.equal(res,null)
      else { assert.deepEqual(res,{x,y}); assert.equal(Object.is(res.x,0)||res.x>0,true) }
    } else if(pick===1){
      assert.equal(address('-'+Math.floor(1+rand()*1e12),'0'),null)
    } else if(pick===2){
      const x=Math.floor(rand()*90)*4,y=Math.floor(rand()*90)*4
      assert.deepEqual(address('00'+x,'0'+y),{x,y})
    } else if(pick===3){
      const bad=['1.5','1e4',' 4','4 ','+4','abc','--0',''][i%8]
      assert.equal(address(bad,'0'),null)
    } else {
      assert.equal(address(String(2**31+Math.floor(rand()*1e9)),'0'),null)
    }
  }
  const src=readFileSync(new URL('./tube.mjs',import.meta.url),'utf8')
  const fixturesCss=readFileSync(new URL('./fixtures.css',import.meta.url),'utf8')
  assert.match(src,/aria-label="X" type="text" inputmode="text" autocomplete="off" spellcheck="false" required/)
  assert.match(src,/aria-label="Y" type="text" inputmode="text" autocomplete="off" spellcheck="false" required/)
  assert.doesNotMatch(src,/maxlength="12"/)
  assert.match(fixturesCss,/width:\s*calc\(2ch \+ 10px\)/)
})

test('ORA-TUBE-SMOOSH • S12.11 large avatars smoosh to tube width while small, medium and unknown stay uncompressed',()=>{
  const rand=rng(0x5a005411)
  for(const kind of ['small','medium',undefined,'bogus','__proto__','toString']){
    for(let i=0;i<25;i++){
      assert.deepEqual(smooshScale(kind,rand()),{x:1,y:1})
    }
  }
  assert.deepEqual(smooshScale('large',0),{x:1,y:1})
  const full=smooshScale('large',1)
  assert.ok(full.x*1.28<=1+1e-9&&full.x<0.8)
  assert.ok(full.y>1.15)
  let prevX=2,prevY=0
  for(let k=0;k<=20;k++){
    const s=smooshScale('large',k/20)
    assert.ok(Number.isFinite(s.x)&&Number.isFinite(s.y)&&s.x>0&&s.y>0)
    assert.ok(s.x<=prevX&&s.y>=prevY)
    prevX=s.x;prevY=s.y
  }
  // Confirm drawRide applies smooshScale to large subject and restores to (1,1) on exit.
  const scales=[]
  const ctx=new Proxy({scale:(x,y)=>scales.push([x,y])},{get:(o,k)=>o[k]??(()=>{})})
  const {floor}=model()
  floor.drawRide(ctx,()=>{},{from:{x:0,y:0,kind:'tube'},to:{x:WAREHOUSE_W,y:0,kind:'iris'},t:0.4,still:false},{x:0,y:0,scaleClass:'large'})
  assert.ok(scales.at(-1)[0]<0.9&&scales.at(-1)[1]>1.05)
  scales.length=0
  floor.drawRide(ctx,()=>{},{from:{x:0,y:0,kind:'tube'},to:{x:WAREHOUSE_W,y:0,kind:'iris'},t:0.4,still:false},{x:0,y:0,scaleClass:'small'})
  assert.deepEqual(scales.at(-1),[1,1])
  scales.length=0
  floor.drawRide(ctx,()=>{},{from:{x:0,y:0,kind:'tube'},to:{x:WAREHOUSE_W,y:0,kind:'iris'},t:4.5,still:false},{x:WAREHOUSE_W,y:0,scaleClass:'large'})
  assert.deepEqual(scales.at(-1),[1,1])
})

test('ORA-TUBE-CHOREO • S12.12-16 rideStage progresses monotonically; underground (3.39, 3.86) hides player with compact iris indicator only',()=>{
  const order=['approach','seal','lift','turn_in','cruise','turn_out','plunge','underground','iris_open','delay','rise','done']
  const seen=[]
  let maxIdx=-1
  for(let ms=-200;ms<=5400;ms+=25){
    const stage=rideStage(ms/1000)
    const idx=order.indexOf(stage)
    assert.ok(idx>=0,'unknown stage '+stage)
    assert.ok(idx>=maxIdx,'stage regressed at '+ms+'ms: '+stage)
    maxIdx=idx
    if(seen.at(-1)!==stage) seen.push(stage)
  }
  assert.deepEqual(seen,order)
  const ops=[],translations=[]
  const ctx=new Proxy({translate:(x,y)=>translations.push([x,y]),fillRect:(...a)=>ops.push(['rect',...a]),ellipse:(...a)=>ops.push(['oval',...a])},{get:(o,k)=>o[k]??(()=>{})})
  const {floor}=model()
  let drawn=0
  floor.drawRide(ctx,()=>drawn++,{from:{x:0,y:0,kind:'tube'},to:{x:WAREHOUSE_W,y:0,kind:'iris'},t:3.6,still:false},{x:WAREHOUSE_W-40,y:0})
  assert.equal(drawn,0,'underground window (3.39, 3.86) must not call drawPlayer')
  assert.equal(ops.filter(o=>o[0]==='rect').length,0,'no dark rectangular slab hiding hatches')
  assert.ok(ops.filter(o=>o[0]==='oval').length>=4,'compact circular iris aperture + blip drawn')
  // Emergence right after 3.86 keeps player visible.
  floor.drawRide(ctx,()=>drawn++,{from:{x:0,y:0,kind:'tube'},to:{x:WAREHOUSE_W,y:0,kind:'iris'},t:3.92,still:false},{x:WAREHOUSE_W,y:0})
  assert.equal(drawn,1,'player visible during emergence at t=3.92')
  // Cruise overhead run is compact (never a 3000px slab) and omitted on return trips.
  ops.length=0
  floor.drawRide(ctx,()=>drawn++,{from:{x:0,y:0,kind:'tube'},to:{x:WAREHOUSE_W,y:0,kind:'iris'},t:2.0,still:false},{x:WAREHOUSE_W/2,y:0})
  assert.ok(ops.filter(o=>o[0]==='rect').every(o=>o[3]<=400),'overhead run stays compact with soft ends')
  ops.length=0
  floor.drawRide(ctx,()=>drawn++,{from:{x:WAREHOUSE_W,y:0,kind:'iris'},to:{x:0,y:0,kind:'tube'},t:2.0,still:false},{x:WAREHOUSE_W/2,y:0})
  assert.equal(ops.filter(o=>o[0]==='rect').length,0,'return leg never spawns overhead tube slicing cabinets')
  translations.length=0;drawn=0
  floor.drawRide(ctx,()=>drawn++,{from:{x:0,y:0,kind:'tube'},to:{x:WAREHOUSE_W,y:0,kind:'iris'},t:4.5,still:false},{x:WAREHOUSE_W,y:0})
  assert.equal(drawn,1)
  assert.equal(translations.length,3,'subject translate, rise translate, and pivot translate')
  assert.ok(translations[1][1]>0&&translations[1][1]<78,'rise translation is index 1')
})

function extractStringLiterals(src) {
  const out=[]
  let i=0
  while(i<src.length){
    const ch=src[i],next=src[i+1]
    if(ch==='/'&&next==='/'){while(i<src.length&&src[i]!=='\n')i++;continue}
    if(ch==='/'&&next==='*'){i+=2;while(i<src.length&&!(src[i]==='*'&&src[i+1]==='/'))i++;i+=2;continue}
    if(ch==="'"||ch==='"'||ch==='`'){
      const quote=ch
      let buf=''
      i++
      while(i<src.length&&src[i]!==quote){
        if(src[i]==='\\'&&i+1<src.length){buf+=src[i]+src[i+1];i+=2;continue}
        buf+=src[i++]
      }
      out.push(buf)
      i++
      continue
    }
    i++
  }
  return out
}

test('ORA-TUBE-ATMO • S12.31 UI copy contains zero explanatory lore text across single, double and template literals',()=>{
  const src=readFileSync(new URL('./tube.mjs',import.meta.url),'utf8')
  const strings=extractStringLiterals(src)
  assert.ok(strings.length>20,'expected real string literals scanned')
  const joined=strings.join(' ')
  assert.doesNotMatch(joined,/\b(tutorial|because|lore|how to|secret|forever|teleport|siberia)\b/i)
})

test('ORA-TUBE-OFFLINE-INIT • offline-first greeting updates from server INITIALIZED and registerStation===false aborts warning',t=>{
  const saved=globalThis.document
  if(!saved)globalThis.document={createElement:()=>({})}
  const storage=new Map()
  let online=false,cb=null,stationReply=true
  const [X,Y,star,copy,go]=Array.from({length:5},()=>({}))
  const slots={div:{},canvas:{getContext:()=>new Proxy({},{get:()=>()=>{}})},form:{elements:[X,Y,star,copy,go]},
    aside:{children:[{},{}],hidden:true},'[type=search]':{value:''},nav:{rows:[],append(b){this.rows.push(b)},replaceChildren(){this.rows=[]}}}
  let closeFn
  const api={
    player:{id:'u1',x:114,y:73},catalog:[],people:()=>[],online:()=>online,
    local:(k,f)=>structuredClone(storage.get(k)??f),save:(k,v)=>storage.set(k,structuredClone(v)),
    panel:()=>({querySelector:s=>slots[s.slice(9)]}),onClose:fn=>{closeFn=fn},close:()=>closeFn?.(),
    say(){},sound(){},freight:()=>({actor:'u1',entries:[],warned:false}),
    registerStation:(p,target,done)=>{if(target)return stationReply;cb=done}
  }
  t.after(()=>{api.close();if(!saved)delete globalThis.document})
  const floor=warehouse(api)
  const term=()=>floor.objects(0,0).find(o=>o.kind==='terminal')
  floor.act(term())
  assert.equal(slots.div.textContent,'INITIALIZED')
  slots.div.textContent='WELCOME'
  api.close()
  online=true
  floor.act(term())
  assert.equal(slots.div.textContent,'WELCOME')
  cb({greeting:'INITIALIZED'})
  assert.equal(slots.div.textContent,'INITIALIZED','server INITIALIZED must not be suppressed')
  stationReply=false
  X.value='105';Y.value='0'
  slots.form.onsubmit({preventDefault(){}})
  assert.equal(slots.div.textContent,'MAINTENANCE')
  assert.equal(storage.get('transit.v1').warned,false,'refused registerStation must not persist warned')
})

test('ORA-TUBE-WARN-AND-NAN • F3 open-panel warning syncs from api.freight(), throwing registerStation fails closed, and NaN ride clocks are safe',t=>{
  const saved=globalThis.document
  if(!saved)globalThis.document={createElement:()=>({})}
  const storage=new Map(),messages=[],trips=[]
  let remote={actor:'u1',entries:[{x:0,y:0}],warned:false},throwStation=false,closeFn
  const [X,Y,star,copy,go]=Array.from({length:5},()=>({}))
  const slots={div:{},canvas:{getContext:()=>new Proxy({},{get:()=>()=>{}})},form:{elements:[X,Y,star,copy,go]},
    aside:{children:[{},{}],hidden:true},'[type=search]':{value:''},nav:{rows:[],append(b){this.rows.push(b)},replaceChildren(){this.rows=[]}}}
  const api={
    player:{id:'u1',x:114,y:73},catalog:[],people:()=>[],online:()=>true,
    local:(k,f)=>structuredClone(storage.get(k)??f),save:(k,v)=>storage.set(k,structuredClone(v)),
    panel:()=>({querySelector:s=>slots[s.slice(9)]}),onClose:fn=>{closeFn=fn},close:()=>closeFn?.(),
    say:m=>messages.push(m),sound(){},transit:p=>trips.push(p),freight:()=>remote,
    registerStation:(p,target)=>{if(target&&throwStation)throw Error('socket closed');return true}
  }
  t.after(()=>{api.close();if(!saved)delete globalThis.document})
  const floor=warehouse(api)
  floor.act(floor.objects(0,0).find(o=>o.kind==='terminal'))
  // Throwing registerStation must not throw or persist warned=true.
  throwStation=true
  X.value='105';Y.value='0'
  assert.doesNotThrow(()=>slots.form.onsubmit({preventDefault(){}}))
  assert.equal(slots.div.textContent,'MAINTENANCE')
  assert.equal(storage.get('transit.v1').warned,false)
  assert.equal(trips.length,0)
  // F3: While Device 1 panel stays open, Device 2 warns on server -> Device 1 says Alrighty without second warning.
  throwStation=false
  remote={actor:'u1',entries:[{x:0,y:0}],warned:true}
  slots.form.onsubmit({preventDefault(){}})
  assert.equal(slots.aside.hidden,true,'must not warn a second time')
  assert.deepEqual(messages,['Alrighty'])
  assert.equal(trips.length,1)
  assert.equal(storage.get('transit.v1').warned,true)
  // Non-finite replayTrip clock, missing/corrupt person coords, and drawRide t=NaN must emit zero NaN transforms/positions.
  const rider={x:0,y:0,trip:[10000,0,0,WAREHOUSE_W,0,0]}
  assert.equal(replayTrip(rider,NaN),rider)
  assert.deepEqual(replayTrip(null,1000),{x:0,y:0,moving:false,ride:null})
  assert.deepEqual(replayTrip(undefined,1000),{x:0,y:0,moving:false,ride:null})
  assert.deepEqual(replayTrip({x:NaN,y:0,trip:[1000,0,0,WAREHOUSE_W,0,0]},1500),{x:0,y:0,moving:false,ride:null})
  // Throwing api.freight() during submit must not emit an unhandled exception.
  api.freight=()=>{throw Error('freight offline')}
  X.value='106';Y.value='0'
  assert.doesNotThrow(()=>slots.form.onsubmit({preventDefault(){}}))
  assert.equal(trips.length,2)
  const ops=[]
  const ctx=new Proxy({rotate:a=>ops.push(['rotate',a]),scale:(x,y)=>ops.push(['scale',x,y]),translate:(x,y)=>ops.push(['translate',x,y])},{get:(o,k)=>o[k]??(()=>{})})
  floor.drawRide(ctx,()=>ops.push(['draw']),{from:{x:0,y:0,kind:'tube'},to:{x:WAREHOUSE_W,y:0,kind:'iris'},t:NaN,still:false},{x:0,y:0})
  assert.equal(ops.length,0,'drawRide(NaN) must emit zero canvas calls')
})

test('ORA-TUBE-FREIGHT-FAIL-CLOSED • F-R3-1 throwing api.freight() fails closed in return mode, unwarned map mode, receipt open/callback, and keeps missing api.freight working',t=>{
  const saved=globalThis.document
  if(!saved)globalThis.document={createElement:()=>({})}
  const makeHarness=(freightFn)=>{
    const storage=new Map(),messages=[],trips=[]
    let closeFn,receiptCb
    const [X,Y,star,copy,go]=Array.from({length:5},()=>({}))
    const slots={div:{},canvas:{getContext:()=>new Proxy({},{get:()=>()=>{}})},form:{elements:[X,Y,star,copy,go]},
      aside:{children:[{},{}],hidden:true},'[type=search]':{value:''},nav:{rows:[],append(b){this.rows.push(b)},replaceChildren(){this.rows=[]}}}
    const api={
      player:{id:'u1',x:WAREHOUSE_W,y:0},catalog:[],people:()=>[],online:()=>true,
      local:(k,f)=>structuredClone(storage.get(k)??f),save:(k,v)=>storage.set(k,structuredClone(v)),
      panel:()=>({querySelector:s=>slots[s.slice(9)]}),onClose:fn=>{closeFn=fn},close:()=>closeFn?.(),
      say:m=>messages.push(m),sound(){},transit:p=>trips.push(p),
      registerStation:(p,target,done)=>{if(!target)receiptCb=done;return true}
    }
    if(freightFn!==undefined)api.freight=freightFn
    return {floor:warehouse(api),api,storage,messages,trips,slots,X,Y,getReceiptCb:()=>receiptCb}
  }
  t.after(()=>{if(!saved)delete globalThis.document})

  // Return mode: freight throws on submit (both calls).
  let failMode='none',calls=0
  const ret=makeHarness(()=>{
    calls++
    if(failMode==='all'||(failMode==='second'&&calls===2))throw Error('freight offline during return')
    return {actor:'u1',entries:[{x:0,y:0}],warned:false}
  })
  t.after(()=>ret.api.close())
  ret.floor.act(ret.floor.objects(WAREHOUSE_W,0).find(o=>o.kind==='iris'))
  failMode='all';ret.X.value='0';ret.Y.value='0'
  assert.doesNotThrow(()=>ret.slots.form.onsubmit({preventDefault(){}}))
  assert.equal(ret.slots.div.textContent,'MAINTENANCE')
  assert.equal(ret.trips.length,0)
  // Return mode: freight succeeds in onsubmit line 509 but throws inside begin() line 338.
  calls=0;failMode='second'
  assert.doesNotThrow(()=>ret.slots.form.onsubmit({preventDefault(){}}))
  assert.equal(ret.messages.at(-1),'Maintenance')
  assert.equal(ret.trips.length,0)

  // Map mode with prefs.warned === false: freight throws on submit (2nd call) -> fail closed.
  let mapFail=false,mapCalls=0
  const mapH=makeHarness(()=>{
    mapCalls++
    if(mapFail==='all'||(mapFail==='second'&&mapCalls===2))throw Error('freight offline')
    return {actor:'u1',entries:[{x:0,y:0}],warned:false}
  })
  t.after(()=>mapH.api.close())
  mapH.api.player.x=114;mapH.api.player.y=73
  mapH.floor.act(mapH.floor.objects(0,0).find(o=>o.kind==='terminal'))
  // Throwing freight inside receipt callback must not emit an unhandled exception.
  mapFail='all'
  assert.doesNotThrow(()=>mapH.getReceiptCb()({greeting:'WELCOME'}))
  assert.equal(mapH.slots.div.textContent,'MAINTENANCE')
  // Throwing freight on 2nd call during unwarned far-coord submit fails closed without setting warned or opening ask.
  mapH.X.value='105';mapH.Y.value='0'
  mapFail='second';mapCalls=0
  assert.doesNotThrow(()=>mapH.slots.form.onsubmit({preventDefault(){}}))
  assert.equal(mapH.slots.div.textContent,'MAINTENANCE')
  assert.equal(mapH.storage.get('transit.v1').warned,false)
  assert.equal(mapH.slots.aside.hidden,true)
  assert.equal(mapH.trips.length,0)
  // Throwing freight on 1st call during unwarned far-coord submit also fails closed.
  mapFail='all';mapCalls=0
  assert.doesNotThrow(()=>mapH.slots.form.onsubmit({preventDefault(){}}))
  assert.equal(mapH.slots.div.textContent,'MAINTENANCE')
  assert.equal(mapH.storage.get('transit.v1').warned,false)
  assert.equal(mapH.slots.aside.hidden,true)
  assert.equal(mapH.trips.length,0)
  // Throwing freight during map() open (line 539, 2nd call after registered() at line 353) must not throw.
  mapH.api.close()
  mapFail='second';mapCalls=0
  assert.doesNotThrow(()=>mapH.floor.act(mapH.floor.objects(0,0).find(o=>o.kind==='terminal')))

  // Losing a socket while opening the station must never crash the action.
  mapH.api.close()
  mapFail='all'
  assert.doesNotThrow(()=>mapH.floor.act(mapH.floor.objects(0,0).find(o=>o.kind==='terminal')))
  assert.equal(mapH.messages.at(-1),'Maintenance')
  mapFail='none'
  for(const send of [()=>false,()=>{throw Error('socket closed')}]){
    mapH.api.registerStation=send
    assert.doesNotThrow(()=>mapH.floor.act(mapH.floor.objects(0,0).find(o=>o.kind==='terminal')))
    assert.equal(mapH.slots.div.textContent,'MAINTENANCE')
    mapH.api.close()
  }
  // Missing api.freight (non-throwing mock environment) still warns once and lets OK emit transit.
  const noFreight=makeHarness(undefined)
  t.after(()=>noFreight.api.close())
  noFreight.api.player.x=114;noFreight.api.player.y=73
  noFreight.floor.act(noFreight.floor.objects(0,0).find(o=>o.kind==='terminal'))
  noFreight.X.value='105';noFreight.Y.value='0'
  noFreight.slots.form.onsubmit({preventDefault(){}})
  assert.equal(noFreight.slots.aside.hidden,false)
  assert.equal(noFreight.storage.get('transit.v1').warned,true)
  noFreight.slots.aside.children[0].onclick()
  assert.equal(noFreight.trips.length,1)
})

test('ORA-TUBE-REPLAY-SAFETY • F-R3-2 sparse trip array holes and F-R3-3 extreme ±1e308 coordinates never emit NaN or Infinity',()=>{
  // F-R3-2: Sparse holes must bypass nothing and return the person untouched.
  const sparse1={x:0,y:0,trip:[1000,,,WAREHOUSE_W,0,0]}
  assert.equal(replayTrip(sparse1,1500),sparse1)
  const sparse2={x:0,y:0,trip:[,0,0,WAREHOUSE_W,0,0]}
  assert.equal(replayTrip(sparse2,1500),sparse2)
  const nonNum={x:0,y:0,trip:['1000',0,0,WAREHOUSE_W,0,0]}
  assert.equal(replayTrip(nonNum,1500),nonNum)
  const shortTrip={x:0,y:0,trip:[1000,0,0,WAREHOUSE_W,0]}
  assert.equal(replayTrip(shortTrip,1500),shortTrip)
  const longTrip={x:0,y:0,trip:[1000,0,0,WAREHOUSE_W,0,0,1]}
  assert.equal(replayTrip(longTrip,1500),longTrip)

  // F-R3-3: Extreme finite coords overflowing dist() or flight() fall back to stationary finite person position.
  for(const [person,now] of [
    [{x:1e308,y:1e308,trip:[0,-1e308,-1e308,0,0,0]},1000],
    [{x:-1e308,y:0,trip:[0,-1e308,0,1e308,0,0]},0],
    [{x:-1e308,y:0,trip:[0,-1e308,0,1e308,0,0]},2000],
    [{x:0,y:0,trip:[0,-1e308,0,1e308,0,0]},2000]
  ]){
    const out=replayTrip(person,now)
    assert.deepEqual(out,{x:person.x,y:person.y,moving:false,ride:null})
    assert.ok(Number.isFinite(out.x)&&Number.isFinite(out.y))
  }
  // Approach interpolation divides left/d before multiplying so a long finite approach cannot overflow to -Infinity.
  const approachFar=replayTrip({x:0,y:0,trip:[0,-1e308,0,-1e308+WAREHOUSE_W,0,0]},2000)
  assert.equal(approachFar.moving,true)
  assert.ok(Number.isFinite(approachFar.x)&&Number.isFinite(approachFar.y))
  assert.equal(approachFar.x,-440)
  assert.equal(approachFar.y,0)
})

test('ORA-TUBE-2X-AND-LABELS • #28269 2x tile spacing, dotted x. y. iris labels (#28303), and word-boundary fitLabel',()=>{
  assert.equal(WAREHOUSE_W,2176)
  assert.equal(WAREHOUSE_H,1792)
  assert.equal(dot({x:0,y:0}),'0. 0.')
  assert.equal(dot({x:0,y:1}),'0. 1.')
  assert.equal(dot({x:6,y:2}),'6. 2.')
  assert.equal(dot({x:5,y:17}),'5. 17.')
  // Iris locations keep a dot after both x and y (#28303).
  for(const p of [{x:0,y:0},{x:1,y:2},{x:12,y:345},{x:42,y:73},{x:101,y:2},{x:150,y:0}]){
    assert.equal(dot(p),`${p.x}. ${p.y}.`)
  }
  for(let x=-5;x<=25;x+=3){
    for(let y=-4;y<=20;y+=4){
      assert.equal(dot({x,y}),`${x}. ${y}.`)
    }
  }
  assert.equal(dot({x:-1,y:-2}),'-1. -2.')
  assert.equal(dot({x:1.5,y:2.5}),'1.5. 2.5.')
  assert.equal(dot({x:-0.5,y:12}),'-0.5. 12.')
  const onlineSmoke=readFileSync(new URL('./online-smoke.mjs',import.meta.url),'utf8')
  const travelSmoke=readFileSync(new URL('./travel-smoke.mjs',import.meta.url),'utf8')
  assert.ok(onlineSmoke.includes("arrived(far,'101. 2.')")&&onlineSmoke.includes("hasText:'0,0'"))
  assert.ok(!onlineSmoke.includes("'101.2'")&&!onlineSmoke.includes("'0.0'"))
  assert.ok(travelSmoke.includes("hint('101. 2.')")&&travelSmoke.includes('/0,0/'))
  assert.ok(!travelSmoke.includes("'101.2'")&&!travelSmoke.includes('/0\\.0/'))
  // Smart word-boundary wrapping prevents mid-word chops like "Pinball Tabl".
  assert.deepEqual(fitLabel('Pinball Table',11,2),['Pinball','Table'])
  assert.deepEqual(fitLabel('Asteroids',11,2),['Asteroids'])
  const clipped=fitLabel('Super Ultra Long Game Title',11,2)
  assert.equal(clipped.length,2)
  assert.ok(clipped.every(l=>l.length<=11))
  assert.ok(clipped[1].endsWith('…'))
})

test('ORA-TUBE-KIOSK-AND-CEILING • #28269 MAP kiosk pedestal stays below housing top and walk-in tube extends into ceiling header',()=>{
  const rects=[],ovals=[],arcs=[]
  const ctx=new Proxy({
    fillRect:(x,y,w,h)=>rects.push({x,y,w,h,fill:ctx.fillStyle}),
    ellipse:(x,y,rx,ry)=>ovals.push({x,y,rx,ry,fill:ctx.fillStyle}),
    arc:(x,y,r,a0,a1)=>arcs.push({x,y,r,a0,a1})
  },{get:(o,k)=>o[k]??(()=>{})})

  // Terminal / MAP kiosk: zero geometry sticks above display housing top (y = -82).
  drawWarehouseItem(ctx,{kind:'terminal',label:'Map',x:0,y:0,w:42,h:36},{time:0})
  assert.ok(rects.length>0)
  for(const r of rects) assert.ok(r.y>=-82,`terminal rect above display top: y=${r.y}`)
  assert.ok(rects.some(r=>r.y===-22&&r.y+r.h>=4),'short floor pedestal connects base to housing bottom')

  // Walk-in tube: extends continuously upward into unified corner bend elbow with no duplicate baked-in ceiling header stub or dark top cap.
  rects.length=0;ovals.length=0;arcs.length=0
  drawWarehouseItem(ctx,{kind:'tube',label:'Tube',x:0,y:0,w:64,h:46},{open:0,shut:0,time:0})
  assert.ok(!rects.some(r=>r.y<=-360&&r.x>=62),'duplicate baked-in ceiling header stub must not be drawn inside tube')
  assert.ok(rects.some(r=>r.w===PIPE_GLASS_W&&r.y===-PIPE_HEADER_OFFSET+PIPE_ELBOW_R),'vertical glass riser uses unified PIPE_GLASS_W and joins elbow at Y-248')
  assert.ok(arcs.length>=3,'smooth corner bend elbow arcs connect vertical riser to ceiling header')
  assert.ok(!ovals.some(o=>o.y<-100&&o.fill==='#101c2a'),'no dark solid cap closing top of tube cylinder')
})

test('ORA-TUBE-ROUTE-TRIP • #28269 iris-to-iris routes through closest registered walk-in and replayTrip supports 8-element stopover tuples',()=>{
  // No registered walk-ins -> fail closed.
  assert.deepEqual(routeTrip({x:1,y:0},{x:5,y:17},[]),[])
  // Direct walk-in return -> single underground leg.
  const direct=routeTrip({x:1,y:0},{x:0,y:0},[{x:0,y:0},{x:8,y:0}])
  assert.equal(direct.length,1)
  assert.equal(direct[0].fromKind,'iris')
  assert.equal(direct[0].toKind,'tube')
  assert.equal(direct[0].underground,true)
  // Iris-to-iris -> 2 legs stopping over at closest registered walk-in (4,0 beats 0,0 and 20,0).
  const multi=routeTrip({x:5,y:1},{x:9,y:2},[{x:0,y:0},{x:4,y:0},{x:20,y:0}])
  assert.equal(multi.length,2)
  assert.deepEqual(multi[0].from,{x:5,y:1})
  assert.deepEqual(multi[0].to,{x:4,y:0})
  assert.equal(multi[0].fromKind,'iris')
  assert.equal(multi[0].toKind,'tube')
  assert.equal(multi[0].underground,true)
  assert.deepEqual(multi[1].from,{x:4,y:0})
  assert.deepEqual(multi[1].to,{x:9,y:2})
  assert.equal(multi[1].fromKind,'tube')
  assert.equal(multi[1].toKind,'iris')
  assert.equal(multi[1].underground,false)
  // Object map format and invalid coords (service void 3,3) handled safely.
  const fromMap=routeTrip({x:1,y:0},{x:6,y:2},{'0,0':{x:0,y:0},'3,3':{x:3,y:3},'1,0':{x:1,y:0}})
  assert.equal(fromMap.length,2)
  assert.deepEqual(fromMap[0].to,{x:0,y:0},'ignores non-walk-in and void entries')
  assert.deepEqual(routeTrip({x:3,y:3},{x:0,y:0},[{x:0,y:0}]),[])
  // 8-element stopover replayTrip tuple: leg1 iris->tube, leg2 tube->iris, terminates ride=null after 10.2s.
  const fromX=WAREHOUSE_W,viaX=0,toX=2*WAREHOUSE_W
  const rider={x:fromX,y:0,trip:[1000,fromX,0,viaX,0,toX,0,1]}
  const leg1=replayTrip(rider,1000+2000)
  assert.equal(leg1.ride.from.kind,'iris')
  assert.equal(leg1.ride.to.kind,'tube')
  const leg2=replayTrip(rider,1000+5100+2000)
  assert.equal(leg2.ride.from.kind,'tube')
  assert.equal(leg2.ride.to.kind,'iris')
  const done=replayTrip(rider,1000+10300)
  assert.equal(done.x,toX)
  assert.equal(done.y,0)
  assert.equal(done.ride,null)
})

test('ORA-TUBE-STEP-CLEAR • #28269 step() handles NaN/negative dt safely and always clears riding() at completion',t=>{
  const saved=globalThis.document
  if(!saved)globalThis.document={createElement:()=>({})}
  const {api,player,press,submit,floor}=model()
  t.after(()=>{api.close();if(!saved)delete globalThis.document})
  press('tube');press('tube');press('tube')
  submit(1,0)
  assert.equal(floor.riding(),true)
  // NaN / negative dt must not corrupt state or leave NaN coords.
  floor.step(NaN)
  floor.step(-5)
  assert.ok(Number.isFinite(player.x)&&Number.isFinite(player.y))
  // Large single dt spikes are clamped to 0.1s so rides cannot be skipped prematurely (RT-13).
  floor.step(0.01) // finish zero-length approach -> r.t = 0
  floor.step(10)
  assert.equal(floor.riding(),true)
  // Advancing past 5.1s in bounded ticks always terminates riding() cleanly at target iris.
  for(let i=0;i<52;i++)floor.step(0.1)
  assert.equal(floor.riding(),false)
  assert.deepEqual(player,{x:WAREHOUSE_W,y:0})
})

test('oracle: matchesWarehouseQuery matches title, id, address, slot, primaryGenre, and secondary genres safely',()=>{
  const entry={
    title:'Burrow Bell',
    id:'burrow-bell',
    address:'1. 0.',
    slot:7,
    primaryGenre:'roguelike',
    genres:['roguelike','Dungeon','puzzle'],
  }
  // Empty / whitespace / nullish queries match everything, even null entries.
  for(const q of ['', '   ', '\t\n', null, undefined]){
    assert.equal(matchesWarehouseQuery(entry,q),true)
    assert.equal(matchesWarehouseQuery(null,q),true)
    assert.equal(matchesWarehouseQuery(undefined,q),true)
  }
  // Direct field matches (case-insensitive + trimmed).
  assert.equal(matchesWarehouseQuery(entry,'  BURROW  '),true,'title match')
  assert.equal(matchesWarehouseQuery(entry,'bell'),true,'partial title match')
  assert.equal(matchesWarehouseQuery(entry,'burrow-BELL'),true,'id match')
  assert.equal(matchesWarehouseQuery(entry,' 1. 0. '),true,'address string match')
  assert.equal(matchesWarehouseQuery(entry,'7'),true,'numeric slot match')
  assert.equal(matchesWarehouseQuery({...entry,slot:'B-12'},'b-12'),true,'string slot match')
  assert.equal(matchesWarehouseQuery(entry,'ROGUELIKE'),true,'primaryGenre match')
  assert.equal(matchesWarehouseQuery(entry,'dungeon'),true,'secondary genre match (mixed case)')
  assert.equal(matchesWarehouseQuery(entry,'  Puzzle '),true,'secondary genre match (trimmed)')
  // Point-object address support.
  assert.equal(matchesWarehouseQuery({title:'Deck',address:{x:3,y:14}},'3. 14.'),true,'point address match')
  // Non-matching queries return false.
  assert.equal(matchesWarehouseQuery(entry,'racing'),false)
  assert.equal(matchesWarehouseQuery(entry,'9. 9.'),false)
  // Missing / null / malformed fields handled cleanly without throwing.
  assert.equal(matchesWarehouseQuery(null,'roguelike'),false)
  assert.equal(matchesWarehouseQuery(undefined,'roguelike'),false)
  assert.equal(matchesWarehouseQuery('not-an-object','roguelike'),false)
  const sparse={title:null,id:undefined,address:null,slot:NaN,primaryGenre:null,genres:[null,42,'Card']}
  assert.equal(matchesWarehouseQuery(sparse,'card'),true)
  assert.equal(matchesWarehouseQuery(sparse,'nan'),false)
  assert.equal(matchesWarehouseQuery(sparse,'utility'),false)
  assert.equal(matchesWarehouseQuery({genres:'not-an-array'},'arcade'),false)
})

test('oracle: warehouse kiosk displays primaryGenre suffix and filters by genre metadata without inline style tags',t=>{
  const saved=globalThis.document
  globalThis.document={createElement:()=>({})}
  const player={x:0,y:0}
  const catalog=[
    {id:'burrow-bell',title:'Burrow Bell',primaryGenre:'roguelike',genres:['roguelike','rpg']},
    {id:'plain-app',title:'Plain App'},
  ]
  const ctx=new Proxy({},{get:()=>()=>{}})
  const form={elements:[{},{},{},{},{}]}
  const slots={div:{},canvas:{getContext:()=>ctx},form,aside:{children:[{},{}]},'[type=search]':{value:''},nav:{rows:[],append(b){this.rows.push(b)},replaceChildren(){this.rows=[]}}}
  let onClose
  const api={
    player,catalog,people:()=>[],online:()=>true,local:(k,f)=>f,save:()=>{},
    panel:()=>({querySelector:s=>slots[s.slice(9)]}),onClose:fn=>{onClose=fn},close:()=>onClose?.(),
    say:()=>{},sound:()=>{},transit:()=>{},launch:()=>{},
  }
  const floor=warehouse(api)
  t.after(()=>{api.close();if(saved)globalThis.document=saved;else delete globalThis.document})
  const tube=floor.objects(player.x,player.y).find(v=>v.kind==='tube')
  floor.act(tube);floor.act(tube);floor.act(tube)
  assert.equal(slots.nav.rows.length,0)
  assert.equal(slots.canvas.hidden,true)
  floor.act(floor.objects(0,0).find(v=>v.kind==='terminal'))
  assert.equal(slots.nav.rows.length,2)
  assert.match(slots.nav.rows[0].textContent,/Burrow Bell · roguelike/)
  assert.doesNotMatch(slots.nav.rows[1].textContent,/·/)
  // Search matches secondary genre even though it is not shown in the button text.
  slots['[type=search]'].value='  RPG  '
  slots['[type=search]'].oninput()
  assert.equal(slots.nav.rows.length,1)
  assert.match(slots.nav.rows[0].textContent,/Burrow Bell/)
  // Search by primaryGenre also matches.
  slots['[type=search]'].value='roguelike'
  slots['[type=search]'].oninput()
  assert.equal(slots.nav.rows.length,1)
  // Search by id also matches.
  slots['[type=search]'].value='plain-app'
  slots['[type=search]'].oninput()
  assert.equal(slots.nav.rows.length,1)
  assert.match(slots.nav.rows[0].textContent,/Plain App/)
  // Zero inline <style> tags or runtime style injection in tube.mjs.
  const src=readFileSync(new URL('./tube.mjs',import.meta.url),'utf8')
  assert.doesNotMatch(src,/<style\b/i)
})

test('network oracle: travel stays on fixed straight sections or radius-62 bends and the inverse retraces every sample',()=>{
  const from={x:0,y:0,kind:'tube'}
  for(const stop of [{x:0,y:0},{x:1,y:0},{x:0,y:6},{x:6,y:5,port:2},{x:500,y:400},{x:4,y:4,port:3}]){
    const to={...stationPoint(stop),kind:'iris'}
    let horizontal=false,vertical=false
    for(let i=0;i<=510;i++){
      const t=i/100,a=tubeFrame(from,to,t),b=tubeFrame(to,from,5.1-t)
      assert.ok(Math.hypot(a.x-b.x,a.y-b.y)<.001)
      if(t<1.17||t>=2.62)continue
      const dx=Math.abs(Math.cos(a.angle)),dy=Math.abs(Math.sin(a.angle))
      if(dx<1e-6)vertical=true
      if(dy<1e-6)horizontal=true
      const next=tubeFrame(from,to,t+.00001)
      if(dx>.001&&dy>.001)assert.ok(Math.hypot(next.x-a.x,next.y-a.y)<.1)
      else assert.ok(Math.min(Math.abs(next.x-a.x),Math.abs(next.y-a.y))<.001)
    }
    assert.ok(horizontal)
    if(to.y!==0)assert.ok(vertical)
    assert.equal(tubeFrame(to,from,.5).x,to.x)
    assert.equal(tubeFrame(to,from,.5).y,to.y)
    assert.equal(tubeFrame(to,from,5).y,0)
  }
})

test('numbered disc oracle: disc-to-disc journeys stop upright at the known entrance',t=>{
  const old=globalThis.document
  globalThis.document={createElement:()=>({})}
  const m=model()
  t.after(()=>{m.api.close();globalThis.document=old})
  m.press('terminal')
  m.submit(1,0);m.advance(340)
  m.press('iris')
  const p=readStop('6.2','5.17')
  assert.deepEqual(p,{x:6,y:5,port:2})
  assert.equal(stationPoint(p,true),null)
  assert.equal(readStop('6.2','5.18'),null)
  m.submit('6.2','5.17')
  m.advance(308)
  assert.deepEqual(m.player,{x:0,y:0})
  assert.deepEqual(m.events.slice(-2).map(e=>[e.phase,e.returning]),[['finish',true],['start',false]])
  m.advance(320)
  assert.deepEqual(m.player,stationPoint(p))
})

test('Underground path oracle • both directions drop at the central intersection and rise at the circle, including reduced motion',()=>{
  const walk={x:4*WAREHOUSE_W,y:-4*WAREHOUSE_H,kind:'tube'}
  for(const stop of [{x:0,y:0},{x:4,y:4},{x:6,y:5,port:2},{x:2,y:1,port:3}]){
    const iris={...stationPoint(stop),kind:'iris'}
    const entry=tubeFrame(walk,iris,3.39)
    const expectedTileX=stop.x*WAREHOUSE_W
    const expectedTileY=-stop.y*WAREHOUSE_H
    assert.equal(entry.x,expectedTileX+176)
    assert.equal(entry.y,expectedTileY-76)
    for(let ms=3390;ms<=3600;ms++){
      const t=ms/1000
      const out=tubeFrame(walk,iris,t),back=tubeFrame(iris,walk,5.1-t)
      for(const v of [out,back]){
        assert.ok(Math.abs(v.y-entry.y)<1e-6||Math.abs(v.x-iris.x)<1e-6)
        assert.ok(Math.hypot(out.x-back.x,out.y-back.y)<1e-6)
      }
    }
    const launch={x:walk.x,y:walk.y,trip:[1000,walk.x,walk.y,iris.x,iris.y,0]}
    const reverse={x:iris.x,y:iris.y,trip:[1000,iris.x,iris.y,walk.x,walk.y,1]}
    for(const ms of [200,1200,1700,3200,3800,4900]){
      const out=replayTrip(launch,1000+ms,true),back=replayTrip(reverse,6100-ms,true)
      assert.equal(out.x,back.x)
      assert.equal(out.y,back.y)
    }
  }
})

test('Direction oracle • an unavailable walk-in must never be converted to a new iris trip',()=>{
  const disc={x:1,y:2,kind:'iris'},dest={x:4,y:0,kind:'tube'}
  assert.deepEqual(routeTrip(disc,dest,[{x:0,y:0}]),[])
  assert.deepEqual(routeTrip({x:0,y:0,kind:'tube'},dest,[dest]),[])
  assert.deepEqual(routeTrip(disc,dest,[dest]).map(p=>p.toKind),['tube'])
  assert.deepEqual(routeTrip(disc,{...dest,kind:'iris'},[dest]).map(p=>p.toKind),['tube','iris'])
})

test('Persistent tube network oracle • overhead headers stay hidden while walking and render via drawOverhead / riding paint',()=>{
  const m=model()
  assert.equal(m.floor.riding(),false)
  const objs=m.floor.objects(0,0)
  const drop=objs.find(o=>o.kind==='drop'&&o.station.x===0&&o.station.y===0)
  assert.ok(drop,'expected persistent drop shaft fixture at tile (0,0)')
  assert.equal(drop.x,176)
  assert.equal(drop.y,-76)
  assert.equal(drop.solid,false)
  let strokes=0,arcs=0
  const ctx=new Proxy({
    stroke(){strokes++},
    arc(){arcs++},
  },{get:(o,k)=>o[k]??(()=>{})})
  m.floor.draw(ctx,0,-100,1200,900)
  assert.equal(strokes,0,'draw() must not render overhead tube pipes while walking (riding()===false)')
  assert.equal(arcs,0,'draw() must not render floating ceiling elbows while walking')
  strokes=0;arcs=0
  m.floor.drawOverhead(ctx,0,-310,1200,600)
  assert.ok(strokes>0,'drawOverhead() must stroke persistent ceiling headers and spines')
  m.floor.paint(ctx,drop,{time:0,riding:false})
  assert.equal(arcs,0,'walking drop paint must end cleanly at ceiling collar without floating elbow')
  m.floor.paint(ctx,drop,{time:0,riding:true})
  assert.ok(arcs>=3,'riding drop shaft must draw curved elbow into ceiling header')
})

test('Teleport abort oracle • abort() cancels active single- and multi-leg rides without resetting player or emitting cancel transit',t=>{
  const old=globalThis.document
  globalThis.document={createElement:()=>({})}
  const m=model()
  t.after(()=>{m.api.close();globalThis.document=old})

  assert.equal(typeof m.floor.abort,'function')

  // Single-leg ride from walk-in tube (0,0) to (1,0).
  m.press('tube');m.press('tube');m.press('tube')
  m.submit(1,0)
  assert.equal(m.floor.riding(),true)
  m.advance(60)
  assert.deepEqual(m.events.map(e=>e.phase),['start'])

  // Simulate admin teleport moving player, then abort active ride.
  m.player.x=-764;m.player.y=1200
  m.floor.abort()
  assert.equal(m.floor.riding(),false)
  assert.deepEqual(m.player,{x:-764,y:1200})
  assert.deepEqual(m.events.map(e=>e.phase),['start'])

  // Advancing further must neither overwrite player nor emit finish/cancel.
  m.advance(120)
  assert.equal(m.floor.riding(),false)
  assert.deepEqual(m.player,{x:-764,y:1200})
  assert.deepEqual(m.events.map(e=>e.phase),['start'])

  // Idempotent when called while idle.
  m.floor.abort()
  assert.equal(m.floor.riding(),false)

  // Multi-leg iris-to-iris stopover ride aborted mid-leg 1 must never execute queued leg 2.
  m.player.x=WAREHOUSE_W;m.player.y=0
  m.press('iris')
  m.submit('6.2','5.17')
  assert.equal(m.floor.riding(),true)
  m.advance(30)
  const eventCount=m.events.length
  m.player.x=-550;m.player.y=2950
  m.floor.abort()
  assert.equal(m.floor.riding(),false)
  m.advance(400)
  assert.equal(m.floor.riding(),false)
  assert.deepEqual(m.player,{x:-550,y:2950})
  assert.equal(m.events.length,eventCount)
})

test('Drop shaft alignment oracle • drop elbow and riser meet Y-310 overhead header with 0px offset across tiles with or without o.station',()=>{
  const m=model()
  const makeCtx=()=>{
    const stack=[[0,0]]
    const rects=[],arcs=[],segments=[]
    let cur=null
    const top=()=>stack[stack.length-1]
    return {
      rects,arcs,segments,
      save(){const [tx,ty]=top();stack.push([tx,ty])},
      restore(){if(stack.length>1)stack.pop()},
      translate(dx,dy){const t=top();t[0]+=dx;t[1]+=dy},
      rotate(){},
      scale(){},
      beginPath(){cur=null},
      moveTo(x,y){const [tx,ty]=top();cur=[tx+x,ty+y]},
      lineTo(x,y){const [tx,ty]=top();const next=[tx+x,ty+y];if(cur)segments.push({x1:cur[0],y1:cur[1],x2:next[0],y2:next[1]});cur=next},
      fillRect(x,y,w,h){const [tx,ty]=top();rects.push({wx:tx+x,wy:ty+y,w,h})},
      arc(cx,cy,r,a0,a1){const [tx,ty]=top();arcs.push({wx:tx+cx,wy:ty+cy,r,a0,a1})},
      ellipse(){},
      fill(){},
      stroke(){},
      fillText(){},
      measureText:()=>({width:20}),
      setLineDash(){},
      createLinearGradient:()=>({addColorStop(){}}),
      createRadialGradient:()=>({addColorStop(){}}),
    }
  }

  // 1. Tile-generated drop fixtures across multiple tile coordinates.
  for(const [tx,ty] of [[0,0],[1,0],[2,1],[4,4]]){
    const X=tx*WAREHOUSE_W,Y=-ty*WAREHOUSE_H
    const drop=m.floor.objects(X,Y).find(o=>o.kind==='drop'&&o.station?.x===tx&&o.station?.y===ty)
    assert.ok(drop,`expected drop fixture at tile (${tx},${ty})`)
    const ctx=makeCtx()
    m.floor.paint(ctx,drop,{time:0})
    const centerArc=ctx.arcs.find(a=>a.r===PIPE_ELBOW_R)
    const outerArc=ctx.arcs.find(a=>a.r===PIPE_ELBOW_OUTER_R)
    const innerArc=ctx.arcs.find(a=>a.r===PIPE_ELBOW_INNER_R)
    const riser=ctx.rects.find(r=>r.w===PIPE_GLASS_W)
    assert.ok(centerArc&&outerArc&&innerArc&&riser,'expected elbow arcs and glass riser')
    assert.equal(centerArc.wx,drop.x+PIPE_ELBOW_R)
    assert.equal(centerArc.wy,Y-PIPE_HEADER_OFFSET+PIPE_ELBOW_R)
    assert.equal(centerArc.wy-centerArc.r,Y-PIPE_HEADER_OFFSET)
    assert.equal(outerArc.wy-outerArc.r,Y-PIPE_HEADER_OFFSET-PIPE_RAIL_OFFSET)
    assert.equal(innerArc.wy-innerArc.r,Y-PIPE_HEADER_OFFSET+PIPE_RAIL_OFFSET)
    assert.equal(riser.wy,Y-PIPE_HEADER_OFFSET+PIPE_ELBOW_R)
    assert.equal(riser.wy+riser.h,drop.y)
  }

  // 2. Standalone drawWarehouseItem with station omitted and with partial station:{}.
  for(const Y of [0,-WAREHOUSE_H,WAREHOUSE_H,-4*WAREHOUSE_H]){
    for(const station of [undefined,{}]){
      const o={kind:'drop',x:INTERSECTION_DROP_DX,y:Y+INTERSECTION_DROP_DY,w:64,h:40,...(station?{station}:{})}
      const ctx=makeCtx()
      drawWarehouseItem(ctx,o,{time:0})
      const centerArc=ctx.arcs.find(a=>a.r===PIPE_ELBOW_R)
      const riser=ctx.rects.find(r=>r.w===PIPE_GLASS_W)
      assert.ok(centerArc&&riser,`expected elbow arc and riser for Y=${Y}, station=${JSON.stringify(station)}`)
      assert.equal(centerArc.wy-centerArc.r,Y-PIPE_HEADER_OFFSET,`elbow top must meet Y-310 without 76px or NaN drift (Y=${Y})`)
      assert.equal(riser.wy,Y-PIPE_HEADER_OFFSET+PIPE_ELBOW_R)
      assert.equal(riser.wy+riser.h,Y+INTERSECTION_DROP_DY)
    }
  }

  // 3. Cross-check against drawOverhead horizontal ceiling header segments.
  for(const [tx,ty] of [[0,0],[2,1]]){
    const X=tx*WAREHOUSE_W,Y=-ty*WAREHOUSE_H
    const drop=m.floor.objects(X,Y).find(o=>o.kind==='drop'&&o.station?.x===tx&&o.station?.y===ty)
    const dropCtx=makeCtx()
    m.floor.paint(dropCtx,drop,{time:0})
    const elbowTop=dropCtx.arcs.find(a=>a.r===PIPE_ELBOW_R).wy-PIPE_ELBOW_R

    const overheadCtx=makeCtx()
    m.floor.drawOverhead(overheadCtx,X,Y-PIPE_HEADER_OFFSET,1200,600)
    const headerSeg=overheadCtx.segments.find(s=>s.y1===Y-PIPE_HEADER_OFFSET&&s.y2===Y-PIPE_HEADER_OFFSET&&s.x1!==s.x2)
    assert.ok(headerSeg,`expected drawOverhead horizontal header at Y-310 (${Y-PIPE_HEADER_OFFSET})`)
    assert.equal(elbowTop-headerSeg.y1,0)
  }
})

test('Unified vertical pipe geometry oracle • tube, drop, and drawOverhead share cross-section constants and headerTop-relative collar',()=>{
  const capture=()=>{
    const stack=[[0,0]]
    const rects=[],arcs=[],ovals=[],segments=[]
    let cur=null
    const top=()=>stack[stack.length-1]
    return {
      rects,arcs,ovals,segments,
      save(){const [tx,ty]=top();stack.push([tx,ty])},
      restore(){if(stack.length>1)stack.pop()},
      translate(dx,dy){const t=top();t[0]+=dx;t[1]+=dy},
      rotate(){},scale(){},
      beginPath(){cur=null},
      moveTo(x,y){const [tx,ty]=top();cur=[tx+x,ty+y]},
      lineTo(x,y){const [tx,ty]=top();const next=[tx+x,ty+y];if(cur)segments.push({x1:cur[0],y1:cur[1],x2:next[0],y2:next[1]});cur=next},
      fillRect(x,y,w,h){const [tx,ty]=top();rects.push({x,y,w,h,wx:tx+x,wy:ty+y,fill:this.fillStyle})},
      arc(cx,cy,r,a0,a1){const [tx,ty]=top();arcs.push({cx,cy,r,a0,a1,wx:tx+cx,wy:ty+cy})},
      ellipse(x,y,rx,ry){const [tx,ty]=top();ovals.push({x,y,rx,ry,wx:tx+x,wy:ty+y})},
      fill(){},stroke(){},fillText(){},measureText:()=>({width:20}),setLineDash(){},
      createLinearGradient:()=>({addColorStop(){}}),
      createRadialGradient:()=>({addColorStop(){}}),
    }
  }

  const m=model()
  const tubeCtx=capture()
  drawWarehouseItem(tubeCtx,{kind:'tube',label:'Tube',x:0,y:0,w:64,h:46},{open:0,shut:0,time:0})
  const dropCtx=capture()
  drawWarehouseItem(dropCtx,{kind:'drop',x:INTERSECTION_DROP_DX,y:INTERSECTION_DROP_DY,w:64,h:40,station:{x:0,y:0}},{time:0})
  const overheadCtx=capture()
  m.floor.drawOverhead(overheadCtx,0,-PIPE_HEADER_OFFSET,1200,600)

  // Shared glass width & elbow radii
  assert.deepEqual(
    tubeCtx.arcs.map(a=>a.r),
    [PIPE_ELBOW_R,PIPE_ELBOW_OUTER_R,PIPE_ELBOW_INNER_R]
  )
  assert.deepEqual(
    dropCtx.arcs.map(a=>a.r),
    [PIPE_ELBOW_R,PIPE_ELBOW_OUTER_R,PIPE_ELBOW_INNER_R]
  )
  assert.ok(tubeCtx.rects.some(r=>r.w===PIPE_GLASS_W))
  assert.ok(dropCtx.rects.some(r=>r.w===PIPE_GLASS_W))

  // Shared ±PIPE_RAIL_OFFSET silver rails across tube, drop, and drawOverhead
  const tubeRailCenters=tubeCtx.rects.filter(r=>r.fill==='#b4c6cc'&&r.w===PIPE_RAIL_W&&r.h>200).map(r=>r.x+r.w/2).sort((a,b)=>a-b)
  const dropRailCenters=dropCtx.rects.filter(r=>r.fill==='#b4c6cc'&&r.w===PIPE_RAIL_W&&r.h>100).map(r=>r.x+r.w/2).sort((a,b)=>a-b)
  assert.deepEqual(tubeRailCenters,[-PIPE_RAIL_OFFSET,PIPE_RAIL_OFFSET])
  assert.deepEqual(dropRailCenters,[-PIPE_RAIL_OFFSET,PIPE_RAIL_OFFSET])
  assert.ok(overheadCtx.segments.some(s=>s.y1===-PIPE_HEADER_OFFSET-PIPE_RAIL_OFFSET&&s.y2===-PIPE_HEADER_OFFSET-PIPE_RAIL_OFFSET))
  assert.ok(overheadCtx.segments.some(s=>s.y1===-PIPE_HEADER_OFFSET+PIPE_RAIL_OFFSET&&s.y2===-PIPE_HEADER_OFFSET+PIPE_RAIL_OFFSET))

  // Drop collar tracks headerTop instead of hardcoded -106/-110/-111
  const expectedShaftTop=-PIPE_HEADER_OFFSET-INTERSECTION_DROP_DY+PIPE_ELBOW_R
  const expectedCollarY=Math.round(expectedShaftTop*0.5)
  assert.ok(dropCtx.ovals.some(o=>o.rx===33&&o.y===expectedCollarY),`expected drop collar at y=${expectedCollarY}`)
  assert.ok(!dropCtx.ovals.some(o=>o.rx===33&&o.y===-106),'old hardcoded -106 collar must be removed')
})

test('ORA-TUBE-NO-DUPES • F8 unseeded warehouse renders each unique cabinet at most once across stations 0..45 with zero primary:false duplicates',()=>{
  const catalog=Array.from({length:414},(_,i)=>({id:'app-'+i,title:'App '+i}))
  const floor=warehouse({
    player:{x:0,y:0},
    catalog,
    people:()=>[],
    online:()=>true,
    local:(k,f)=>f,
    save:()=>{},
    say:()=>{},
    sound:()=>{},
    transit:()=>{},
    launch:()=>{},
  })
  const seen=new Map()
  let totalCabinets=0
  for(let stationIdx=0;stationIdx<48;stationIdx++){
    const p=directory(stationIdx*24)
    const objs=floor.objects(p.x*WAREHOUSE_W,-p.y*WAREHOUSE_H)
      .filter(o=>o.kind==='cabinet'&&o.station.x===p.x&&o.station.y===p.y)
    for(const o of objs){
      totalCabinets++
      assert.equal(o.primary,true,`station (${p.x},${p.y}) must never spawn primary:false duplicate for ${o.game?.id}`)
      assert.equal(seen.has(o.game.id),false,`duplicate cabinet ${o.game.id} at (${p.x},${p.y}); already at ${seen.get(o.game.id)}`)
      seen.set(o.game.id,`${p.x},${p.y}`)
    }
  }
  assert.equal(totalCabinets,catalog.length,'every unique catalog item appears exactly once')
  assert.equal(seen.size,catalog.length)
})


