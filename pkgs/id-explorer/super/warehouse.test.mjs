import test from 'node:test'
import assert from 'node:assert/strict'
import {nearestOutlet,readStop,warehouse,address,directory,replayTrip,WAREHOUSE_W,WAREHOUSE_H,dot,layoutForStation,walkInDirectory,pickRandomCabinetStation} from './tube.mjs'
import {CABINET_REGISTRY,CABINET_INDEX} from './cabinet-registry.mjs'
import {destination} from './world.mjs'
import {gap,catalog as buildSuperCatalog} from './play.mjs'

const W=WAREHOUSE_W,H=WAREHOUSE_H,MAP_SCALE=0.15,MAX=2**31-1
const center=(x,y)=>({x:x*W,y:-y*H})
const local={x:0,y:0}

function station(t,storage=new Map()) {
  const player={...local},people=[],signals=[],messages=[],copies=[],paint=[]
  let opened=0,cleanup,online=true
  const panel={querySelector:key=>slots[key.slice(9)]}
  const context=new Proxy({},{
    get(target,key){
      if(key in target)return target[key]
      return (...args)=>paint.push([key,target.fillStyle,...args])
    }
  })
  const [x,y,star,copy,go]=Array.from({length:5},()=>({}))
  const form={elements:[x,y,star,copy,go]}
  const rows=[],menu={append:b=>rows.push(b),replaceChildren:()=>{rows.length=0}}
  const canvas={getContext:()=>context,getBoundingClientRect:()=>({left:0,top:0,width:620,height:508})}
  const status={},ask={children:[{},{}]},search={value:''}
  const slots={div:status,form,nav:menu,canvas,aside:ask,'[type=search]':search}
  for(const [k,v] of Object.entries({document:{createElement:()=>({})},navigator:{clipboard:{writeText:s=>copies.push(s)}}})){
    const old=Object.getOwnPropertyDescriptor(globalThis,k)
    Object.defineProperty(globalThis,k,{value:v,configurable:true})
    t.after(()=>{if(old)Object.defineProperty(globalThis,k,old);else delete globalThis[k]})
  }
  function close(){cleanup?.();cleanup=null}
  t.after(close)
  const api={
    player,people:()=>people,online:()=>online,
    catalog:Array.from({length:400},(_,i)=>({id:'c'+i,title:'Cabinet '+i})),
    local:(k,d)=>structuredClone(storage.get(k)??d),save:(k,v)=>storage.set(k,structuredClone(v)),
    say:m=>messages.push(m),sound(){},transit:p=>signals.push(p),close,
    panel:()=>{close();search.value='';opened++;return panel},onClose:fn=>{cleanup=fn}
  }
  let floor=warehouse(api)
  const find=kind=>floor.objects(player.x,player.y).filter(o=>o.kind===kind)
    .sort((a,b)=>Math.hypot(a.x-player.x,a.y-player.y)-Math.hypot(b.x-player.x,b.y-player.y))[0]
  function use(kind){const o=find(kind);assert.ok(o,kind);floor.act(o)}
  function put(a,b){x.value=String(a);y.value=String(b);form.oninput()}
  function submit(a=x.value,b=y.value){put(a,b);form.onsubmit({preventDefault(){}})}
  function advance(n=420,input={}){for(let i=0;i<n;i++)floor.step(1/60,input)}
  return {api,player,people,signals,messages,copies,paint,form,rows,canvas,status,ask,search,star,copy,
    use,put,submit,advance,find,opened:()=>opened,get floor(){return floor},
    offline:()=>{online=false},reload:()=>{close();floor=warehouse(api)}}
}

test('S12 grid oracle • each district has 15 matching host and browser arrivals and one walk-in',t=>{
  const {floor}=station(t)
  for(const base of [0,4,40000,MAX-3]) {
    let entries=0,irises=0
    for(let i=0;i<16;i++){
      const x=base+i%4,y=base+Math.floor(i/4),p={x,y},point=center(x,y)
      const objects=floor.objects(point.x,point.y)
      const iris=objects.find(o=>o.kind==='iris'),tube=objects.find(o=>o.kind==='tube')
      assert.equal(!!tube,i===0)
      assert.equal(!!iris,i!==15)
      assert.equal(!!address(x,y),!!iris)
      const host=destination(local,{source:local,target:p})
      if(!iris){
        assert.equal(host,null)
        assert.equal(objects.some(o=>o.game),false)
        continue
      }
      irises++
      if(tube)entries++
      assert.equal(iris.label,x+'. '+y+'.')
      assert.ok(Math.hypot(host.x-iris.x,host.y-iris.y)<.001)
      assert.ok(objects.every(o=>!o.solid||gap(iris,o)>20))
      assert.ok(objects.filter(o=>o.game).every(o=>o.primary===true))
      if(base===0) assert.equal(objects.filter(o=>o.game).length,24)
      else if(base>=40000) assert.equal(objects.filter(o=>o.game).length,0)
      const home=destination(host,{source:p,target:local,returning:true})
      assert.ok(home.x===0&&home.y===0)
    }
    assert.deepEqual([entries,irises],[1,15])
  }
})

test('S12 sparse index oracle • a virtual million-title catalogue visits only a single bank per lookup',()=>{
  let reads=0
  const catalog=new Proxy({length:1000000},{get:(target,k)=>{
    if(k==='length')return target.length
    assert.ok(Number.isInteger(+k)&&+k>=0&&+k<target.length)
    reads++
    return {id:'g'+k,title:'Game '+k}
  }})
  const floor=warehouse({catalog,player:local,local:(k,d)=>d})
  for(const i of [0,23,24,359,360,361,35999,999999]){
    const p=directory(i),pos=center(p.x,p.y),before=reads
    const objects=floor.objects(pos.x,pos.y)
    assert.ok(objects.some(o=>o.primary&&o.game.id==='g'+i))
    assert.ok(reads-before<=24)
  }
  for(let i=1;i<=55;i++){
    const old=reads
    floor.objects((MAX-i)*W,-(MAX-1)*H)
    assert.equal(reads-old,0,'out-of-range stations read zero duplicate catalog entries')
  }
  const old=reads
  floor.objects(0,0)
  assert.equal(reads-old,24,'old tile was evicted')
  floor.objects(0,0)
  assert.equal(reads-old,24,'warm lookup reuses the same tile')
})

test('S12.3/5/9/20 • sparse visits persist per iris and never silently register map pillars',t=>{
  const storage=new Map(),m=station(t,storage)
  for(let i=0;i<100;i++){
    const x=4*i*5000000
    const objects=m.floor.objects(x*W,0)
    const iris=objects.find(o=>o.kind==='iris'),tube=objects.find(o=>o.kind==='tube')
    const post=objects.find(o=>o.kind==='terminal')
    assert.ok(gap(tube,post)-tube.w/2>=44)
    assert.ok(objects.some(o=>o.kind==='crate')&&objects.some(o=>o.kind==='shelf'))
    if(i===0) assert.ok(objects.filter(o=>o.game).length>objects.length/2)
    else assert.equal(objects.filter(o=>o.game).length,0,'far stations must not spawn duplicate cabinets')
    Object.assign(m.player,{x:iris.x,y:iris.y})
    m.advance(2)
  }
  const data=storage.get('transit.v1')
  assert.equal(Object.keys(data.visited).length,100)
  assert.deepEqual(data.entries,{})
  assert.ok(JSON.stringify(data).length<3000)
})

test('S12.6/18/19/21/30/34 • search, copy, shortcut and return without typing coordinates',async t=>{
  const m=station(t)
  m.use('terminal')
  m.search.value='cabinet 399'
  m.search.oninput()
  assert.equal(m.rows.length,1)
  m.rows[0].onclick()
  const loc=directory(399)
  const selected=m.floor.objects(loc.x*W,-loc.y*H).find(o=>o.game?.id==='c399')
  const target=nearestOutlet(loc,selected)
  assert.equal(m.status.textContent,'Cabinet 399')
  await m.copy.onclick()
  assert.deepEqual(readStop(...m.copies[0].split(',')),target)
  m.star.onclick()
  m.reload()
  m.use('tube')
  assert.equal(m.form.hidden,false,'bookmark alone does not unlock the shortcut')
  assert.ok(m.canvas.hidden)
  assert.deepEqual(readStop(...m.form.elements.slice(0,2).map(el=>el.value)),target)
  assert.equal(m.rows.length,0)
  m.submit()
  m.advance()
  assert.equal(m.signals.at(-1).phase,'finish')
  assert.deepEqual(m.signals.at(-1).target,target)
  m.reload()
  m.use('iris')
  assert.equal(m.rows.length,1)
  m.rows[0].onclick();m.submit();m.advance()
  assert.deepEqual(m.player,local)
  m.reload()
  m.use('tube')
  assert.ok(m.canvas.hidden&&!m.form.hidden)
  assert.equal(m.rows.length,1)
  m.rows[0].onclick()
  m.advance()
  assert.deepEqual(m.signals.at(-1).target,target)
  m.use('iris')
  m.submit(4,4)
  assert.equal(m.status.textContent,'NOT FOUND','unopened return station is unavailable')
  assert.equal(m.floor.riding(),false)
})

test('S12.25–29/35–39 • signed grid, shared distance warning and new versus repeat display survive reloads',t=>{
  const m=station(t)
  m.use('tube');m.use('tube')
  assert.equal(m.opened(),0)
  m.use('tube')
  assert.equal(m.status.textContent,'INITIALIZED')
  for(const [x,y] of [[-1,5],[1,-1],[3,3],[MAX+1,0],[0,MAX+1],['3.5',2]]){
    m.submit(x,y)
    assert.equal(m.status.textContent,'NOT FOUND')
    assert.equal(m.floor.riding(),false)
  }
  m.submit('0100','100')
  assert.equal(m.floor.riding(),true,'warning is strictly greater than one hundred')
  m.floor.cancel()
  m.reload()
  m.use('terminal')
  assert.equal(m.status.textContent,'WELCOME')
  m.submit(2,101)
  assert.equal(m.ask.hidden,false)
  assert.equal(m.floor.riding(),false)
  m.ask.children[1].onclick()
  m.reload();m.use('terminal');m.submit(2,101)
  assert.equal(m.messages.at(-1),'Alrighty')
  m.advance()
  assert.deepEqual(m.player,center(2,101))
  for(const x of [4,8]){
    Object.assign(m.player,center(x,0))
    m.use('terminal')
    assert.equal(m.status.textContent,'REGISTERED')
    m.reload();m.use('terminal')
    assert.equal(m.status.textContent,'WELCOME')
  }
  m.submit(100001,0)
  assert.equal(m.ask.hidden,true)
  m.advance()
  assert.ok(m.player.x===100001*W&&m.player.y===0)
})

test('S12.22/23/38 • map projects the occupied cabinet, person and changing session in the same info field',t=>{
  const m=station(t),cab=m.find('cabinet')
  m.people.push({name:'Mica',color:'#7fafe2',x:cab.x,y:cab.y+42,game:cab.game.id})
  m.use('terminal')
  const labels=()=>m.paint.filter(([op])=>op==='fillText').map(a=>a[2])
  assert.ok(labels().includes('Mica')&&labels().includes(cab.label))
  assert.ok(m.paint.some(([op,color])=>op==='fill'&&color==='#7fafe2'))
  assert.ok(m.paint.some(([op,color])=>op==='fillRect'&&color==='#ffca55'))
  m.canvas.onclick({clientX:310+cab.x*MAP_SCALE,clientY:254+cab.y*MAP_SCALE})
  assert.equal(m.status.textContent,cab.label)
  m.canvas.onclick({clientX:310+cab.x*MAP_SCALE,clientY:254+(cab.y+42)*MAP_SCALE})
  assert.equal(m.status.textContent,'Mica')
  m.people[0].game=''
  m.paint.length=0
  m.reload();m.use('terminal')
  assert.ok(labels().includes('Mica')&&!labels().includes(cab.label))
  assert.ok(!m.paint.some(([op,color])=>op==='fillRect'&&color==='#ffca55'))
})

test('S12.32/33 • weak movement survives, sustained opposition and two reversals cancel without teleport',t=>{
  const m=station(t)
  for(const gesture of ['hold','jiggle','light']){
    Object.assign(m.player,{x:70,y:72})
    m.use('terminal')
    m.submit(1,0)
    if(gesture==='hold'){
      m.advance(9,{x:1,y:1})
      assert.equal(m.floor.riding(),true)
      m.advance(1,{x:1,y:1})
    }else if(gesture==='jiggle'){
      for(const x of [1,-1,1])m.advance(1,{x,y:0})
    }else{
      m.advance(18,{x:.2,y:.1})
      assert.ok(m.player.x>0&&m.player.x<70)
      m.advance()
      assert.equal(m.signals.at(-1).phase,'finish')
      continue
    }
    assert.equal(m.floor.riding(),false)
    assert.equal(m.signals.at(-1).phase,'cancel')
    assert.ok(m.player.x<70&&m.player.x>0)
  }
})

test('S12.12–16 • replay oracle observes lift, two turns, hidden approach, gradual rise and control handoff',t=>{
  const m=station(t),rotations=[],translations=[]
  const context=new Proxy({
    rotate:r=>rotations.push(r),translate:(x,y)=>translations.push([x,y])
  },{get:(o,k)=>o[k]??(()=>{})})
  const rider={...local,trip:[1000,0,0,W*10,0,0]}
  function capture(ms){
    let visible=false
    rotations.length=translations.length=0
    const s=replayTrip(rider,1000+ms)
    m.floor.drawRemote(context,s,()=>{visible=true})
    return {s,visible,angle:rotations.at(-1),rise:translations[1]?.[1]}
  }
  assert.ok(capture(900).s.y< -50)
  assert.equal(capture(2000).angle,Math.PI/2)
  assert.equal(capture(3100).angle,Math.PI)
  const hidden=capture(3600)
  assert.equal(hidden.visible,false)
  assert.ok(capture(3500).s.x>W*10&&capture(3500).s.x<W*10+176)
  assert.equal(hidden.s.x,W*10)
  assert.ok(capture(4250).rise>capture(4750).rise)
  assert.equal(capture(5050).rise,0)
  assert.equal(replayTrip(rider,6150).ride,null)
})

test('S12.9/32 • approaching from the east edge clears the solid pedestal at every step',t=>{
  const m=station(t)
  Object.assign(m.player,{x:145,y:74})
  const pillar=m.find('terminal')
  m.use('terminal');m.submit(1,0)
  for(let i=0;i<64;i++){
    m.advance(1)
    assert.ok(gap(m.player,pillar)>=10)
  }
  m.advance()
  assert.equal(m.signals.at(-1).phase,'finish')
})

test('S12.22/39 • the portrait renderer receives both identities and subsequent tubes respond immediately',t=>{
  const m=station(t),icons=[]
  m.api.avatar=(c,p)=>icons.push([p.id,p.avatar])
  Object.assign(m.player,{id:'home',avatar:'aa'})
  m.people.push({id:'remote',avatar:'bb',x:40,y:0,name:'Eli'})
  m.use('terminal')
  assert.deepEqual(icons,[['remote','bb'],['home','aa']])
  Object.assign(m.player,center(4,4))
  m.use('tube')
  assert.equal(m.status.textContent,'WELCOME')
  assert.equal(m.canvas.hidden,true)
  m.use('terminal')
  assert.equal(m.status.textContent,'REGISTERED')
})

import {machine} from './tube.mjs'

function rng(seed) {
  let a=seed>>>0
  return ()=>{
    a=(a+0x6d2b79f5)>>>0
    let t=Math.imul(a^a>>>15,1|a)
    t=(t+Math.imul(t^t>>>7,61|t))^t
    return ((t^t>>>14)>>>0)/4294967296
  }
}

test('ORA-WH-SPARSE • 200 seeded cells preserve determinism, obstacle clearance, dotted labels and non-mutating variants',t=>{
  const m=station(t)
  const rand=rng(0x59a25e01)
  const sampleBase=(x,y)=>({id:'asteroids',title:'Asteroids',launch:'/try/player/?app=asteroids'})
  for(let i=0;i<200;i++){
    const x=i<4?i:i<8?MAX-3+(i-4):Math.floor(rand()*(MAX+1))
    const y=i<4?i:i<8?MAX-3+(i-4):Math.floor(rand()*(MAX+1))
    const p={x,y},pos=center(x,y)
    const first=m.floor.objects(pos.x,pos.y).filter(o=>o.station.x===x&&o.station.y===y)
    const second=m.floor.objects(pos.x,pos.y).filter(o=>o.station.x===x&&o.station.y===y)
    assert.deepEqual(first.map(o=>[o.kind,o.x,o.y,o.label]),second.map(o=>[o.kind,o.x,o.y,o.label]))
    const iris=first.find(o=>o.kind==='iris')
    const tube=first.find(o=>o.kind==='tube')
    assert.equal(!!tube,x%4===0&&y%4===0)
    assert.equal(!!iris,!(x%4===3&&y%4===3))
    if(iris){
      assert.equal(iris.label,x+'. '+y+'.')
      for(const o of first) if(o.solid) assert.ok(gap(iris,o)>=20)
    }
    for(const o of first) if(o.solid) assert.ok(Math.abs(o.x-pos.x)-o.w/2>=80)
    const orig=sampleBase(x,y)
    const snap=structuredClone(orig)
    machine(orig,p,i%24)
    assert.deepEqual(orig,snap,'machine() must not mutate input')
  }
})

test('ORA-WH-CLEARANCE • #27753 perimeter clearance around terminal, single 3-tap bypass, tap reset on switch/terminal and multi-bookmark quick mode',t=>{
  const storage=new Map()
  const m=station(t,storage)
  const pillar=m.find('terminal')
  // Scan perimeter starts around terminal box [93..135] x [55..91].
  let checked=0,checkedLarge=0
  for(let sx=70;sx<=190;sx+=5) for(let sy=35;sy<=135;sy+=5){
    const startGap=gap({x:sx,y:sy},pillar)
    if(startGap<10)continue
    Object.assign(m.player,{x:sx,y:sy})
    m.use('terminal');m.submit(1,0)
    let minGap=Infinity
    for(let k=0;k<40&&m.floor.riding();k++){
      m.advance(3)
      minGap=Math.min(minGap,gap(m.player,pillar))
    }
    m.floor.cancel(false)
    assert.ok(minGap>=9.99,`start (${sx},${sy}) clipped terminal: minGap=${minGap}`)
    checked++
    if(startGap>=12.8){
      assert.ok(minGap>=12.79,`large start (${sx},${sy}) clipped terminal: minGap=${minGap}`)
      checkedLarge++
    }
  }
  assert.ok(checked>200&&checkedLarge>150)

  // Reset dormancy tap count on terminal open so 2 taps + terminal + 1 tap does not bypass dormancy.
  const mTerm=station(t,new Map())
  mTerm.use('tube');mTerm.use('tube')
  assert.equal(mTerm.opened(),0)
  mTerm.use('terminal')
  assert.equal(mTerm.opened(),1)
  // Fresh storage to verify actor-switch tap reset as well.
  const storage2=new Map()
  const m2=station(t,storage2)
  let remote={actor:'a1',entries:[],warned:false}
  m2.api.freight=()=>remote
  m2.api.registerStation=()=>{}
  m2.use('tube');m2.use('tube')
  assert.equal(m2.opened(),0)
  remote={actor:'a2',entries:[],warned:false}
  m2.use('tube') // actor switched -> taps reset to 0, this is tap 1 not tap 3!
  assert.equal(m2.opened(),0)
  m2.use('tube');assert.equal(m2.opened(),0)
  m2.use('tube');assert.equal(m2.opened(),1) // 3rd tap after switch opens map once
  assert.equal(m2.status.textContent,'INITIALIZED')
  m2.use('tube') // already initialized -> opens immediately as WELCOME
  assert.equal(m2.opened(),2)
  assert.equal(m2.status.textContent,'WELCOME')

  // Multi-bookmark quick mode (S12.21): 2 visited bookmarks appear, 1 unvisited excluded, map hidden.
  const a=directory(24),b=directory(48),unvisited=directory(72)
  const prefs=storage2.get('transit.v1')
  prefs.marks={[a.x+','+a.y]:a,[b.x+','+b.y]:b,[unvisited.x+','+unvisited.y]:unvisited}
  prefs.visited={[a.x+','+a.y]:true,[b.x+','+b.y]:true}
  storage2.set('transit.v1',prefs)
  remote={actor:'a2',entries:[{x:0,y:0}],warned:false}
  m2.reload()
  m2.use('tube')
  assert.ok(m2.canvas.hidden&&!m2.form.hidden,'quick mode keeps coordinates but hides the map')
  assert.equal(m2.rows.length,2,'only visited bookmarks appear')
  m2.search.value=dot(b)
  m2.search.oninput()
  assert.equal(m2.rows.length,1)
  m2.rows[0].onclick()
  assert.equal(m2.floor.riding(),true)
  assert.deepEqual(m2.signals.at(-1).target,b)
})

test('ORA-WH-ZERO-OVERLAP • #28269 zero pairwise bounding-box overlap among props and clear floor stencils on walk-in, non-walk-in and void tiles',t=>{
  const m=station(t)
  const sampleTiles=[
    {x:0,y:0}, // row-0 walk-in
    {x:1,y:0}, // row-0 non-walk-in iris
    {x:4,y:4}, // interior walk-in
    {x:5,y:17}, // interior non-walk-in iris
    {x:3,y:3}, // void tile
    {x:7,y:11} // distant void tile
  ]
  const overlaps=(a,b)=>Math.abs(a.x-b.x)<(a.w+b.w)/2 && Math.abs(a.y-b.y)<(a.h+b.h)/2
  for(const p of sampleTiles){
    const pos=center(p.x,p.y)
    const props=m.floor.objects(pos.x,pos.y).filter(o=>o.station.x===p.x&&o.station.y===p.y)
    assert.ok(props.length>0)
    // Check every unique pair for zero bounding-box overlap.
    for(let i=0;i<props.length;i++){
      for(let j=i+1;j<props.length;j++){
        const a=props[i],b=props[j]
        assert.equal(
          overlaps(a,b),false,
          `tile ${dot(p)} overlap: ${a.kind}(${a.label})@(${a.x-pos.x},${a.y-pos.y}) ${a.w}x${a.h} vs ${b.kind}(${b.label})@(${b.x-pos.x},${b.y-pos.y}) ${b.w}x${b.h}`
        )
      }
      // Every prop stays inside its tile bounds.
      const o=props[i]
      assert.ok(Math.abs(o.x-pos.x)+o.w/2<=W/2,`${dot(p)} prop ${o.kind} out of X bounds`)
      assert.ok(o.y-pos.y-o.h/2>=-H/2,`${dot(p)} prop ${o.kind} out of north Y bounds`)
      assert.ok(o.y-pos.y+o.h/2<=(p.y?H/2:208),`${dot(p)} prop ${o.kind} out of south Y bounds`)
    }
    // Painted floor coordinate stencils at (±560, 14) stay in open aisle lane (clear of props & yellow lines at ±132).
    for(const sx of [-560,560]){
      const stencil={x:pos.x+sx,y:pos.y+0,w:120,h:44}
      assert.ok(Math.abs(stencil.y-pos.y)+stencil.h/2<132,'floor stencil clear of yellow dashed lines')
      for(const o of props){
        assert.equal(overlaps(stencil,o),false,`tile ${dot(p)} stencil overlaps ${o.kind} at (${o.x-pos.x},${o.y-pos.y})`)
      }
    }
    // Confirm skipProps mode skips prop drawing without throwing.
    const ops=[]
    const ctx=new Proxy({fillRect:(...a)=>ops.push(['rect',...a]),fillText:(...a)=>ops.push(['text',...a])},{get:(o,k)=>o[k]??(()=>{})})
    m.floor.draw(ctx,pos.x,pos.y,600,400,{skipProps:true})
    assert.ok(ops.some(op=>op[0]==='text'&&op[1]===dot(p)),`tile ${dot(p)} floor stencil rendered cleanly`)
  }
  // Confirm cabinets are spread beyond old crammed tile spacing.
  const cabs=m.floor.objects(0,0).filter(o=>o.kind==='cabinet'&&o.station.x===0&&o.station.y===0)
  assert.equal(cabs.length,24)
  for(let i=0;i<cabs.length;i++){
    for(let j=i+1;j<cabs.length;j++){
      assert.ok(Math.hypot(cabs[i].x-cabs[j].x,cabs[i].y-cabs[j].y)>=115,'cabinets well spaced in varied clusters')
    }
  }
})

test('WAVE5 immutable registry • pinned cabinet entries are unique, frozen, and cover the 24-slot front bank',()=>{
  assert.ok(Object.isFrozen(CABINET_REGISTRY))
  assert.ok(CABINET_REGISTRY.length>=280)
  assert.equal(new Set(CABINET_REGISTRY).size,CABINET_REGISTRY.length)
  assert.equal(CABINET_REGISTRY[0],'rally')
})

test('WAVE5 progressive spreading • outer rings spread wider with zero overlaps',t=>{
  const inner=layoutForStation({x:0,y:1})
  const outer1=layoutForStation({x:4,y:5})
  const outer6=layoutForStation({x:24,y:25})
  assert.notDeepEqual(layoutForStation({x:0,y:0}),layoutForStation({x:3,y:0}))
  const meanRadius=pts=>pts.reduce((s,[x,y])=>s+Math.hypot(x,y),0)/pts.length
  assert.ok(meanRadius(outer1)>meanRadius(inner),'r=1 spreads beyond r=0')
  assert.ok(meanRadius(outer6)>meanRadius(outer1),'r=6 spreads beyond r=1')
  const m=station(t)
  const overlaps=(a,b)=>Math.abs(a.x-b.x)<(a.w+b.w)/2 && Math.abs(a.y-b.y)<(a.h+b.h)/2
  for(const p of [{x:4,y:5},{x:24,y:25}]){
    const props=m.floor.objects(p.x*W,-p.y*H).filter(o=>o.station.x===p.x&&o.station.y===p.y)
    for(let i=0;i<props.length;i++){
      for(let j=i+1;j<props.length;j++){
        assert.equal(overlaps(props[i],props[j]),false,`outer tile ${dot(p)} overlap ${props[i].kind} vs ${props[j].kind}`)
      }
    }
  }
})

test('WAVE5 per-walk-in single-copy map & random cabinet selector',()=>{
  const cat=Array.from({length:60},(_,i)=>({id:'app-'+i,title:'App '+i}))
  const originMap=walkInDirectory({x:0,y:0},cat)
  const eastMap=walkInDirectory({x:8,y:0},cat)
  assert.equal(originMap.size,60)
  assert.equal(eastMap.size,60)
  assert.deepEqual(originMap.get('app-5'),directory(5))
  for(const g of cat){
    const a=originMap.get(g.id),b=eastMap.get(g.id)
    assert.ok(address(b.x,b.y),'canonical stop must be valid reachable iris')
    assert.deepEqual(a,b,'every walk-in resolves each unique cabinet to its single canonical stop')
  }
  const pick=pickRandomCabinetStation(cat,()=>0.5)
  assert.equal(pick.game.id,'app-30')
  assert.deepEqual(pick.station,directory(30))
})


test('Warehouse geometry oracle • varied stable bays, wide aisles and accessible approaches from row zero to MAX',t=>{
  const {floor}=station(t)
  const layouts=new Set()
  for(let i=0;i<1024;i++){
    const x=i<32?i:i<64?MAX-i:Math.imul(i,19349663)&MAX
    const y=i<32?0:i<64?MAX-4:Math.imul(i,73856093)&MAX
    if(!address(x,y))continue
    const p={x,y},layout=layoutForStation(p)
    assert.deepEqual(layoutForStation(p),layout)
    layouts.add(JSON.stringify(layout))
    assert.equal(layout.length,24)
    const furniture=floor.objects(x*W,-y*H).filter(o=>o.kind!=='cabinet')
    for(const [slot,[dx,dy]] of layout.entries()){
      assert.ok(Math.abs(dx)>=150&&Math.abs(dx)<=825)
      assert.ok(Math.abs(dy)>=132&&Math.abs(dy)<=815)
      if(!y)assert.ok(dy<0,'row zero must leave the hotel entrance clear')
      if(slot%2===1)assert.ok(layout[slot-1][0]*dx<0,'neighbors in the catalog are on opposite aisles')
      for(const [tx,ty] of layout.slice(0,slot)){
        assert.ok(Math.hypot(dx-tx,dy-ty)>=(y?228:162),'cabinet spacing leaves room to play and pass')
      }
      for(const prop of furniture){
        assert.ok(Math.abs(x*W+dx-prop.x)>prop.w/2+60||Math.abs(-y*H+dy-prop.y)>prop.h/2+60,
          'clear of '+prop.kind)
      }
    }
  }
  assert.ok(layouts.size>=900,'independent stations must not reuse the same local geometry')
})

test('Warehouse discovery oracle • each advertised cabinet exists exactly once with zero duplicates across districts',()=>{
  for(const n of [1,17,24,59,60,359,360,361,385,400,720,1024]){
    const catalog=Array.from({length:n},(_,i)=>({id:'app-'+i,title:'Game '+i}))
    const floor=warehouse({catalog,player:local,local:(k,d)=>d})
    const seen=new Set()
    const totalStations=Math.ceil(n/24)+10
    for(let s=0;s<totalStations;s++){
      const p=directory(s*24)
      const cabs=floor.objects(p.x*W,-p.y*H).filter(o=>o.game&&o.station.x===p.x&&o.station.y===p.y)
      for(const c of cabs){
        assert.equal(c.primary,true)
        assert.equal(seen.has(c.game.id),false,`duplicate ${c.game.id} in n=${n}`)
        seen.add(c.game.id)
      }
    }
    assert.equal(seen.size,n)
    for(const origin of [local,{x:4,y:0},{x:8,y:12},{x:MAX-3,y:MAX-3}]){
      const listing=walkInDirectory(origin,catalog)
      assert.equal(listing.size,n)
      for(const [id,p] of listing){
        const stock=floor.objects(p.x*W,-p.y*H)
        assert.ok(stock.some(o=>o.game?.id===id&&o.primary===true),'map sends players to the canonical primary cabinet')
      }
    }
  }
})

test('Cabinet grouping oracle • ordinary stations mix small trios with six- and nine-cabinet bays',()=>{
  const counts=new Set()
  for(let x=0;x<30;x++){
    const layout=layoutForStation({x,y:2})
    for(const east of [false,true]){
      const onSide=layout.filter(([dx])=>(dx>0)===east)
      assert.equal(onSide.length,12)
      for(const south of [false,true])counts.add(onSide.filter(([,dy])=>(dy>0)===south).length)
    }
  }
  assert.deepEqual(counts,new Set([3,6,9]))
})

test('Return routing oracle • a numbered outlet and the transfer chooser use the same closest known walk-in',t=>{
  const m=station(t)
  m.use('terminal')
  Object.assign(m.player,center(4,0))
  m.use('terminal')
  m.submit('2.2','0.17')
  m.advance()
  assert.equal(m.player.x,2*W+744)
  m.use('iris')
  assert.deepEqual(m.form.elements.slice(0,2).map(v=>Number(v.value)),[4,0])
  m.submit('1.1','0.17')
  assert.deepEqual(m.signals.at(-1).target,{x:4,y:0})
  m.advance(700)
  assert.equal(m.player.x,W-744)
  m.use('iris')
  m.submit()
  assert.deepEqual(m.signals.at(-1).target,local)
})

test('numbered outlets agree with the host across the lattice, including boundary rows',t=>{
  const {floor}=station(t)
  for(const [x,y] of [[0,0],[1,0],[4,4],[6,5],[MAX-1,MAX-1]]){
    const stops=floor.objects(x*W,-y*H).filter(o=>o.kind==='iris')
    assert.equal(stops.length,y?5:4)
    for(const o of stops){
      const out=destination(local,{source:local,target:o.station})
      assert.ok(out&&Math.hypot(o.x-out.x,o.y-out.y)===0)
      const home=destination(out,{source:o.station,target:local,returning:true})
      assert.ok(home&&home.x===0&&home.y===0)
      if(o.station.port){
        assert.equal(destination(local,{source:local,target:o.station,returning:true}),null)
        assert.deepEqual(readStop(...o.label.split(', ')),o.station)
      }
    }
  }
  for(const port of [0,4,5,'2',-1,2.3,null]){
    assert.equal(destination(local,{source:local,target:{x:0,y:0,port}}),null)
  }
})

test('Preselection oracle • each entrance keeps its own numbered destination through reload and travel',t=>{
  const storage=new Map(),m=station(t,storage)
  const preset=()=>readStop(...m.form.elements.slice(0,2).map(el=>el.value))
  m.use('terminal')
  m.put('6.2','5.17')
  m.api.close()
  Object.assign(m.player,center(4,0))
  m.use('terminal')
  m.put('3.1','2.17')
  m.reload()
  m.use('tube')
  assert.deepEqual(preset(),{x:3,y:2,port:1})
  m.api.close()
  Object.assign(m.player,local)
  m.use('tube')
  assert.equal(m.canvas.hidden,true)
  assert.deepEqual(preset(),{x:6,y:5,port:2})
  m.submit()
  m.advance()
  assert.deepEqual(m.signals.at(-1).target,{x:6,y:5,port:2})
  const data=storage.get('transit.v1')
  assert.equal(data.selections.length,2)
  assert.equal(data.selection.walkIn,'4,0')
})

test('Return page oracle • viewing older stops keeps recent returns and the nearest transfer valid',async t=>{
  for(const direct of [true,false]){
    const m=station(t)
    const home={x:4,y:0},older={x:12,y:0}
    const welcome={actor:'same',entries:[home,local],warned:false,nextCursor:7}
    m.api.freight=()=>welcome
    m.api.stationPage=async cursor=>{
      assert.equal(cursor,7)
      return {actor:welcome.actor,entries:[older],hasMore:false,nextCursor:null}
    }
    Object.assign(m.player,center(5,0))
    m.use('iris')
    assert.deepEqual(m.form.elements.slice(0,2).map(el=>Number(el.value)),[4,0])
    await m.rows.find(b=>b.textContent==='Older stops').onclick()
    assert.ok(m.rows.some(b=>b.textContent.includes('12,0')))
    assert.ok(!m.rows.some(b=>b.textContent.includes('4,0')))
    if(direct)m.submit()
    else m.submit('6.2','5.17')
    assert.equal(m.signals.length,1)
    assert.equal(m.signals[0].returning,true)
    assert.deepEqual(m.signals[0].target,home)
    m.advance(700)
    assert.deepEqual(m.signals.map(v=>v.returning),direct?[true,true]:[true,true,false,false])
    assert.equal(m.player.x,direct?4*W:6*W+744)
    assert.equal(m.player.y,direct?0:-5*H)
  }
})

test('Return authorization oracle • a revoked destination cannot turn into an iris transfer',t=>{
  const m=station(t)
  const old={x:4,y:0}
  let welcome={actor:'same',entries:[old,local],warned:false}
  m.api.freight=()=>welcome
  Object.assign(m.player,center(5,0))
  m.use('iris')
  welcome={...welcome,entries:[local]}
  m.submit()
  assert.equal(m.floor.riding(),false)
  assert.deepEqual(m.signals,[])
  assert.equal(m.messages.at(-1),'NOT FOUND')
})

test('F8 oracle • super/play.mjs admits cartridge-machine VM hosts, filters non-game platform/fixture entries, and deduplicates chip-8 vs chip8',()=>{
  const listings=[
    {id:'chip8',title:'CHIP-8 VM',kind:'app',launch:'/try/player/?app=chip8'},
    {id:'chip-8',title:'CHIP-8',kind:'cartridge-machine',launch:'/try/platforms/?id=chip-8'},
    {id:'chip-8-bare',title:'CHIP-8 Bare',kind:'app',launch:'/try/player/?app=chip-8-bare'},
    {id:'wasm-4',title:'WASM-4',kind:'cartridge-machine',launch:'/try/platforms/?id=wasm-4'},
    {id:'web-wasm',title:'Web WASM',kind:'platform',launch:'/try/platforms/?id=web-wasm'},
    {id:'pool-fixture',title:'Pool Fixture',kind:'fixture-subset',launch:'/try/player/?app=pool-fixture'},
    {id:'cat-platform',title:'Cat Platform',category:'platform',launch:'/try/platforms/?id=cat-platform'},
    {id:'asteroids',title:'Asteroids',kind:'app',launch:'/try/player/?app=asteroids'},
  ]
  const out=buildSuperCatalog(listings)
  const ids=new Set(out.map(x=>x.id))
  assert.equal(ids.has('chip8'),true,'canonical chip8 Roc app stays in catalog')
  assert.equal(ids.has('chip-8'),false,'semantic duplicate chip-8 is excluded')
  assert.equal(ids.has('wasm-4'),true,'cartridge-machine VM host cabinet admitted')
  assert.equal(ids.has('web-wasm'),false,'platform showcase excluded')
  assert.equal(ids.has('pool-fixture'),false,'fixture-subset excluded')
  assert.equal(ids.has('cat-platform'),false,'category=platform excluded')
  assert.equal(ids.has('asteroids'),true,'normal game app preserved')
  // Even without kind='cartridge-machine', bare chip-8 is deduplicated against chip8.
  const bareOut=buildSuperCatalog([
    {id:'chip8',title:'CHIP-8 VM',launch:'/try/player/?app=chip8'},
    {id:'chip-8',title:'CHIP-8',launch:'/try/platforms/?id=chip-8'},
  ])
  assert.equal(bareOut.some(x=>x.id==='chip8'),true)
  assert.equal(bareOut.some(x=>x.id==='chip-8'),false)
})

test('F8 oracle • CABINET_REGISTRY appends dos, snes, genesis, psx, n64 while preserving existing indices',()=>{
  assert.equal(CABINET_INDEX.rally,0)
  assert.equal(CABINET_INDEX.chip8,51)
  assert.ok(CABINET_REGISTRY.length>=422)
  assert.equal(new Set(CABINET_REGISTRY).size,CABINET_REGISTRY.length)
  for(const vmId of ['dos','snes','genesis','psx','n64']){
    assert.ok(Number.isInteger(CABINET_INDEX[vmId]),`missing VM ${vmId} in CABINET_REGISTRY`)
    assert.ok(CABINET_INDEX[vmId]>=417,`new VM ${vmId} must be appended at index >= 417`)
  }
})

