import {readFileSync} from 'node:fs'
import {test} from 'node:test'
import assert from 'node:assert/strict'
import {art,SCALE_FACTORS} from './art.mjs'
import {backroomShroudAlpha,BACKROOM_MAX_X,BACKROOM_MIN_X,computeCamera,computeLabelView,createChatTimestamps,createFrameScheduler,formatReducedMotionIndicator,resolveSyncState} from './main.mjs'

function recorder(extra={}) {
  let depth=0
  const labels=[],paints=[],scales=[],ellipses=[],rotates=[]
  const c=new Proxy({
    save(){depth++},
    restore(){assert.ok(--depth>=0)},
    scale(x,y){scales.push([x,y])},
    rotate(a){rotates.push(a)},
    ellipse(x,y,rx,ry){ellipses.push([x,y,rx,ry])},
    fillText(s){labels.push(s)},
    createRadialGradient(){return {addColorStop(){}}},
    fillRect(...args){assert.ok(args.every(Number.isFinite));paints.push(this.fillStyle)},
    ...extra,
  },{get:(o,key)=>key in o?o[key]:(()=>{})})
  return {c,labels,paints,scales,ellipses,rotates,balanced:()=>assert.equal(depth,0)}
}

test('sprite oracle • all poses leave the shared world transform intact and honor trim colors without the profile module',()=>{
  const player={id:'guest',color:'#114488',x:-550,y:2950}
  const {avatar}=art({player,skin:{neon:['#00779a']},online:()=>false})
  for(const emote of ['sit','fall','dance','wave','♥','']) {
    const {c,labels,paints,balanced}=recorder()
    avatar(c,{...player,emote,jump:35,drunk:.7,moving:true,face:-1})
    balanced()
    assert.deepEqual(labels,[])
    assert.ok(paints.includes('#114488') && paints.includes('#00779a'))
  }
})

test('marquee oracle • both directions expose a game title, online play lights only the selected game',()=>{
  for(const online of [false,true]) for(const facing of ['north','south']) {
    const {cabinet}=art({player:{},people:()=>[{game:'birds'}],online:()=>online})
    for(const game of [{id:'birds',title:'Flight'},{id:'cars',title:'Cruise'}]) {
      const {c,labels,balanced}=recorder()
      cabinet(c,{x:18,y:24,game,facing})
      assert.equal(labels[0],game.title.toUpperCase())
      assert.equal(labels.includes('LIVE'),online && game.id==='birds')
      balanced()
    }
  }
})

test('scale & fall oracle (S5.7, S8.9) • small/medium/large/unknown scale sprite and shadow around feet anchor',()=>{
  assert.deepEqual(SCALE_FACTORS,{small:0.82,medium:1.0,large:1.28})
  const {avatar}=art({player:{id:'p'},online:()=>true})
  for(const [scaleClass,expected] of [['small',0.82],['medium',1.0],['large',1.28],['unknown',1.0]]){
    const {c,scales,ellipses,rotates,balanced}=recorder()
    avatar(c,{id:'peer',x:100,y:200,emote:'fall',scaleClass,face:1})
    balanced()
    assert.ok(Math.abs(scales[0][0]-expected)<1e-9)
    assert.ok(Math.abs(scales[0][1]-expected)<1e-9)
    assert.ok(Math.abs(ellipses[0][2]-22*expected)<1e-9)
    assert.ok(Math.abs(ellipses[0][3]-5*expected)<1e-9)
    assert.ok(rotates.some(a=>Math.abs(a-Math.PI*0.46)<1e-9))
  }
})

test('skin.overrides & syncState oracle • applies optional overrides, renders stale/offline-authored* greyscale safely',()=>{
  const {avatar}=art({player:{id:'me'},online:()=>true,skin:{overrides:{coat:'#223344',trim:'#556677',skinTint:'#ffaa88',ink:'#110022'}}})
  const styled=recorder()
  avatar(styled.c,{id:'me',x:0,y:0})
  styled.balanced()
  assert.ok(styled.paints.includes('#223344')&&styled.paints.includes('#556677')&&styled.paints.includes('#ffaa88')&&styled.paints.includes('#110022'))
  const filterCtx=recorder({filter:'none'})
  avatar(filterCtx.c,{id:'peer',x:0,y:0,syncState:'stale'})
  filterCtx.balanced()
  assert.equal(filterCtx.c.filter,'grayscale(1)')
  const noFilterCtx=recorder()
  avatar(noFilterCtx.c,{id:'peer2',x:0,y:0,syncState:'offline-authored*'})
  noFilterCtx.balanced()
  assert.ok(noFilterCtx.paints.includes('#7f828d')&&noFilterCtx.paints.includes('#b2b5be'))
  assert.equal(resolveSyncState({syncState:'offline-authored*'},true),'offline-authored*')
  assert.equal(resolveSyncState({},false),'stale')
  assert.equal(resolveSyncState({},true),'live')
})

test('faceImage retry oracle • transient failure retries after cooldown instead of caching head:null permanently',t=>{
  let calls=0,clock=1000
  t.mock.method(Date,'now',()=>clock)
  const descriptors=['DOMParser','XMLSerializer','Image'].map(k=>[k,Object.getOwnPropertyDescriptor(globalThis,k)])
  t.after(()=>{for(const [k,d] of descriptors){if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]}})
  globalThis.DOMParser=class{
    parseFromString(source){
      if(!source)return {documentElement:{querySelector:()=>null}}
      return {documentElement:{
        querySelector:()=>({previousElementSibling:{localName:'g',hasAttribute:()=>true}}),
        replaceChildren(){},setAttribute(){},
      }}
    }
  }
  globalThis.XMLSerializer=class{serializeToString(){return '<svg></svg>'}}
  globalThis.Image=class{complete=true;naturalWidth=96;src=''}
  const profiles={
    decodePortrait:()=>null,
    portraitFor:()=>({}),
    portraitSVG(){
      calls++
      if(calls===1)throw new Error('transient')
      if(calls===2)return ''
      return '<svg></svg>'
    }
  }
  const drawn=[]
  const {avatar}=art({player:{id:'me'},profiles,online:()=>true})
  const make=()=>recorder({drawImage:()=>drawn.push(1)})
  avatar(make().c,{id:'u1',x:0,y:0})
  assert.equal(calls,1)
  assert.equal(drawn.length,0)
  clock+=500
  avatar(make().c,{id:'u1',x:0,y:0})
  assert.equal(calls,1)
  clock+=600
  avatar(make().c,{id:'u1',x:0,y:0})
  assert.equal(calls,2)
  assert.equal(drawn.length,0)
  clock+=1100
  avatar(make().c,{id:'u1',x:0,y:0})
  assert.equal(calls,3)
  assert.equal(drawn.length,1)
})

test('FrameScheduler oracle (#27766, S3.17) • 60->30->60Hz with 0ms recovery and reduced-motion idle stop',()=>{
  const sched=createFrameScheduler()
  assert.equal(sched.step(0,null,true).shouldDraw,true)
  assert.equal(sched.step(17,22,true).effectiveHz,60)
  assert.equal(sched.step(34,25,true).effectiveHz,60)
  const slowDrop=sched.step(51,21,true)
  assert.equal(slowDrop.effectiveHz,30)
  assert.equal(slowDrop.shouldDraw,false)
  const alt=[67.7,84.4,101.1,117.8].map(t=>sched.step(t,5,true).shouldDraw)
  assert.deepEqual(alt,[true,false,true,false])
  for(let i=1;i<=12;i++)sched.step(117.8+i*16.7,0,true)
  assert.equal(sched.getState().effectiveHz,60)
  const idleSched=createFrameScheduler({prefersReducedMotion:true})
  assert.equal(idleSched.step(0,0,false).shouldDraw,true)
  const quiet=idleSched.step(16.7,0,false)
  assert.equal(quiet.shouldDraw,false)
  assert.equal(quiet.requestIdleStop,true)
  idleSched.markDirty()
  assert.equal(idleSched.step(33.4,0,false).shouldDraw,true)
  assert.equal(idleSched.step(50.1,0,false).requestIdleStop,true)
})

test('Camera & shroud oracle (S11.1, S11.10) • edge-pins Backroom on wide viewport, snaps on reduced motion, guards 0 size, shrouds pre-discovery',()=>{
  const b={left:BACKROOM_MIN_X,right:BACKROOM_MAX_X,top:780,bottom:1840}
  const wide=computeCamera({player:{x:100,y:1310},cam:{x:0,y:1310},viewportW:1920,viewportH:1080,bounds:b,reducedMotion:true,dt:1/60})
  assert.equal(wide.valid,true)
  assert.equal(wide.snapped,true)
  assert.ok(Math.abs((wide.x+wide.w/2)-BACKROOM_MAX_X)<1e-9)
  assert.equal(computeCamera({player:{x:0,y:0},cam:{x:0,y:0},viewportW:0,viewportH:500,bounds:b}).valid,false)
  assert.equal(backroomShroudAlpha({playerX:-100,playerY:1310,camX:-500,viewW:600}),1)
  const mid=backroomShroudAlpha({playerX:-60,playerY:1310,camX:-292,viewW:600})
  assert.ok(mid>0&&mid<1)
  assert.equal(backroomShroudAlpha({playerX:-60,playerY:1310,camX:-292,viewW:600,reducedMotion:true}),0)
  assert.equal(backroomShroudAlpha({playerX:0,playerY:100,camX:0,viewW:600}),0)
})

test('HUD insets, chat timestamps, reduced-motion badge & Warehouse ball gate oracle (#27710, #27795, #27723, S8.14)',()=>{
  const view=computeLabelView(100,200,400,300,1,{top:80,bottom:120,left:10,right:10})
  assert.equal(view.top,200-150+80)
  assert.equal(view.bottom,200+150-120)
  let t=10
  const tracker=createChatTimestamps(()=>t)
  tracker.markSubmit('m1',10)
  t=12;tracker.markEcho('m1')
  t=18;tracker.markPaint('m1')
  assert.deepEqual(tracker.summary(),{key:'m1',submitToEchoMs:2,echoToPaintMs:6,submitToPaintMs:8})
  assert.equal(formatReducedMotionIndicator(null),'')
  assert.match(formatReducedMotionIndicator({label:'heavy_intoxication'}),/heavy/i)
  const mainSrc=readFileSync(new URL('./main.mjs',import.meta.url),'utf8')
  assert.match(mainSrc,/\n\s*atmo\.draw\(\.\.\.scene\)/)
  assert.match(mainSrc,/if\(y\+h\/2>=220\)atmo\.effects\(\.\.\.scene\)/)
})
