import {readFileSync} from 'node:fs'
import {test} from 'node:test'
import assert from 'node:assert/strict'
import {art,SCALE_FACTORS} from './art.mjs'
import {applyGrayscale,backroomShroudAlpha,BACKROOM_MAX_X,BACKROOM_MIN_X,bindPointerControl,computeCamera,computeDomInsets,computeLabelView,createChatTimestamps,createFrameScheduler,formatReducedMotionIndicator,isBackroomShrouded,matchPendingSubmit,resolveSyncState} from './main.mjs'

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
    let arcs=0
    const {c,paints,scales,ellipses,rotates,balanced}=recorder({arc(){arcs++}})
    avatar(c,{id:'peer',x:100,y:200,emote:'fall',scaleClass,face:1})
    balanced()
    assert.ok(Math.abs(scales[0][0]-expected)<1e-9)
    assert.ok(Math.abs(scales[0][1]-expected)<1e-9)
    assert.ok(Math.abs(ellipses[0][2]-22*expected)<1e-9)
    assert.ok(Math.abs(ellipses[0][3]-5*expected)<1e-9)
    assert.ok(rotates.some(a=>Math.abs(a-Math.PI*0.46)<1e-9))
    assert.ok(paints.includes('#ffe883'),'fall pose must render dizzy star glints')
    assert.ok(arcs>=1,'fall pose must render dizzy arc above fallen head')
  }
})

test('skin.overrides & syncState oracle • applies optional overrides, renders stale/offline-authored* greyscale safely, clips skinTint & handles throwing filter',()=>{
  const {avatar}=art({player:{id:'me'},online:()=>true,skin:{overrides:{coat:'#223344',trim:'#556677',skinTint:'#ffaa88',ink:'#110022'}}})
  const rects=[]
  let clipCalls=0
  const styled=recorder({
    clip(){clipCalls++},
    fillRect(x,y,w,h){assert.ok([x,y,w,h].every(Number.isFinite));rects.push({x,y,w,h,fill:this.fillStyle});this.paints?.push?.(this.fillStyle)},
  })
  avatar(styled.c,{id:'me',x:0,y:0})
  styled.balanced()
  assert.ok(rects.some(r=>r.fill==='#223344')&&rects.some(r=>r.fill==='#556677')&&rects.some(r=>r.fill==='#ffaa88')&&rects.some(r=>r.fill==='#110022'))
  assert.ok(clipCalls>=1,'skinTint must clip to head ellipse')
  assert.ok(!rects.some(r=>r.fill==='#110022'&&r.x===-8&&r.y===-22&&r.w===16&&r.h===1),'inkTone must not paint a 1px horizontal rim line')
  const filterCtx=recorder({filter:'none'})
  avatar(filterCtx.c,{id:'peer',x:0,y:0,syncState:'stale'})
  filterCtx.balanced()
  assert.equal(filterCtx.c.filter,'grayscale(1)')
  const throwing={save(){},restore(){},fillRect(){},beginPath(){},ellipse(){},fill(){},translate(){},scale(){},rotate(){},globalAlpha:1}
  Object.defineProperty(throwing,'filter',{get:()=>'none',set(){throw new TypeError('readonly filter')}})
  avatar(throwing,{id:'peerThrow',x:0,y:0,syncState:'stale'})
  assert.ok(throwing.globalAlpha<1,'throwing filter must fall back to reduced alpha')
  const throwingGetter={save(){},restore(){},fillRect(){},beginPath(){},ellipse(){},fill(){},translate(){},scale(){},rotate(){},globalAlpha:1}
  Object.defineProperty(throwingGetter,'filter',{get(){throw new TypeError('filter getter exploded')},set(){}})
  assert.doesNotThrow(()=>avatar(throwingGetter,{id:'peerThrowGet',x:0,y:0,syncState:'stale'}))
  assert.ok(throwingGetter.globalAlpha<1,'throwing filter getter must fall back to reduced alpha')
  assert.doesNotThrow(()=>applyGrayscale(throwingGetter),'main.mjs applyGrayscale must catch throwing getter')
  const noFilterCtx=recorder()
  avatar(noFilterCtx.c,{id:'peer2',x:0,y:0,syncState:'offline-authored*'})
  noFilterCtx.balanced()
  assert.ok(noFilterCtx.paints.includes('#7f828d')&&noFilterCtx.paints.includes('#b2b5be'))
  assert.equal(resolveSyncState({syncState:'offline-authored*'},true),'offline-authored*')
  assert.equal(resolveSyncState({syncState:'live'},false),'stale')
  assert.equal(resolveSyncState({syncState:'stale'},true),'stale')
  assert.equal(resolveSyncState({syncState:'offline-authored*'},false),'offline-authored*')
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

test('faceImage onerror & retry cap oracle • executes head.onerror() branch and stops retrying after 5 failures',t=>{
  let calls=0,clock=1000
  const images=[]
  t.mock.method(Date,'now',()=>clock)
  const descriptors=['DOMParser','XMLSerializer','Image'].map(k=>[k,Object.getOwnPropertyDescriptor(globalThis,k)])
  t.after(()=>{for(const [k,d] of descriptors){if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]}})
  globalThis.DOMParser=class{
    parseFromString(){
      return {documentElement:{
        querySelector:()=>({previousElementSibling:{localName:'g',hasAttribute:()=>true}}),
        replaceChildren(){},setAttribute(){},
      }}
    }
  }
  globalThis.XMLSerializer=class{serializeToString(){return '<svg></svg>'}}
  globalThis.Image=class{complete=true;naturalWidth=96;src='';onerror=null;constructor(){images.push(this)}}
  const profiles={
    decodePortrait:()=>null,
    portraitFor:()=>({}),
    portraitSVG(){calls++;return '<svg></svg>'}
  }
  const drawn=[]
  const {avatar}=art({player:{id:'me'},profiles,online:()=>true})
  const make=()=>recorder({drawImage:()=>drawn.push(1)})
  avatar(make().c,{id:'u-err',x:0,y:0})
  assert.equal(calls,1)
  assert.equal(typeof images[0].onerror,'function')
  // Repeated onerror fires on the SAME Image must only consume 1 retry attempt.
  for(let r=0;r<5;r++)images[0].onerror()
  clock+=1500
  avatar(make().c,{id:'u-err',x:0,y:0})
  assert.equal(calls,2,'repeated onerror on one Image must count as only 1 retry')
  // Trigger remaining distinct Image onerror failures until the cap of 5 is reached.
  for(let i=1;i<5;i++){
    images[i].onerror()
    clock+=1500
    avatar(make().c,{id:'u-err',x:0,y:0})
  }
  assert.equal(calls,5,'expected retry cap at 5 total attempts')
  clock+=60000
  avatar(make().c,{id:'u-err',x:0,y:0})
  assert.equal(calls,5,'must stay capped after retries>=5')
})

test('FrameScheduler oracle (#27766, S3.17) • 60->30->60Hz with 0ms recovery, mid-band reset, backward clock & reduced-motion idle stop',()=>{
  const sched=createFrameScheduler()
  assert.equal(sched.step(0,null,true).shouldDraw,true)
  assert.equal(sched.step(17,22,true).effectiveHz,60)
  assert.equal(sched.step(34,25,true).effectiveHz,60)
  // Mid-band workMs resets slowStreak so 2 slow + 1 mid + 1 slow stays 60Hz.
  assert.equal(sched.step(51,14,true).effectiveHz,60)
  assert.equal(sched.getState().slowStreak,0)
  assert.equal(sched.step(68,25,true).effectiveHz,60)
  assert.equal(sched.step(85,22,true).effectiveHz,60)
  const slowDrop=sched.step(102,21,true)
  assert.equal(slowDrop.effectiveHz,30)
  assert.equal(slowDrop.shouldDraw,false)
  const alt=[118.7,135.4,152.1,168.8].map(t=>sched.step(t,5,true).shouldDraw)
  assert.deepEqual(alt,[true,false,true,false])
  // Mid-band resets fastStreak too.
  assert.equal(sched.step(185.5,14,true).effectiveHz,30)
  assert.equal(sched.getState().fastStreak,0)
  for(let i=1;i<=12;i++)sched.step(185.5+i*16.7,0,true)
  assert.equal(sched.getState().effectiveHz,60)
  // Backward clock jump resets lastDrawMs cleanly without stalling.
  assert.equal(sched.step(5000,5,true).shouldDraw,true)
  assert.equal(sched.step(4000,5,true).shouldDraw,true)
  assert.equal(sched.step(4017,5,true).shouldDraw,true)
  const idleSched=createFrameScheduler({prefersReducedMotion:true})
  assert.equal(idleSched.step(0,0,false).shouldDraw,true)
  const quiet=idleSched.step(16.7,0,false)
  assert.equal(quiet.shouldDraw,false)
  assert.equal(quiet.requestIdleStop,true)
  idleSched.markDirty()
  assert.equal(idleSched.step(33.4,0,false).shouldDraw,true)
  assert.equal(idleSched.step(50.1,0,false).requestIdleStop,true)
  for(const bad of [{drawHz:0,simHz:0},{drawHz:-5,simHz:-5},{drawHz:NaN,simHz:Infinity}]){
    const s=createFrameScheduler(bad)
    const step=s.step(0,0,true)
    assert.equal(step.effectiveHz,60)
    assert.ok(Math.abs(step.simDtSec-1/60)<1e-12)
  }
  const capped=createFrameScheduler({drawHz:30,fallbackDrawHz:120})
  for(let i=1;i<=3;i++)capped.step(100+i*40,25,true)
  assert.equal(capped.getState().effectiveHz,30,'fallbackDrawHz must never exceed drawHz on slow frames')
})

test('Camera & shroud oracle (S11.1, S11.10) • edge-pins Backroom, snaps on reduced motion, shrouds Hall/Den viewers & preserves Hall/Den remote labels',()=>{
  const b={left:BACKROOM_MIN_X,right:BACKROOM_MAX_X,top:780,bottom:1840}
  const wide=computeCamera({player:{x:100,y:1310},cam:{x:0,y:1310},viewportW:1920,viewportH:1080,bounds:b,reducedMotion:true,dt:1/60})
  assert.equal(wide.valid,true)
  assert.equal(wide.snapped,true)
  assert.ok(Math.abs((wide.x+wide.w/2)-BACKROOM_MAX_X)<1e-9)
  assert.equal(computeCamera({player:{x:0,y:0},cam:{x:0,y:0},viewportW:0,viewportH:500,bounds:b}).valid,false)
  assert.equal(backroomShroudAlpha({playerX:-100,playerY:1310,camX:-500,viewW:600}),1)
  assert.equal(backroomShroudAlpha({playerX:840,playerY:1310,camX:840,viewW:660}),1,'Hall east-wall viewer must see Backroom shrouded')
  assert.equal(backroomShroudAlpha({playerX:900,playerY:1310,camX:900,viewW:1230}),1,'Hall viewer must see Backroom shrouded')
  assert.equal(backroomShroudAlpha({playerX:2100,playerY:800,camX:2100,viewW:1230}),1,'Den viewer must see Backroom shrouded')
  assert.equal(backroomShroudAlpha({playerX:839,playerY:1310,camX:839,viewW:660}),0,'Backroom interior viewer unshrouds')
  const mid=backroomShroudAlpha({playerX:-60,playerY:1310,camX:-292,viewW:600})
  assert.ok(mid>0&&mid<1)
  assert.equal(backroomShroudAlpha({playerX:-60,playerY:1310,camX:-292,viewW:600,reducedMotion:true}),0)
  assert.equal(backroomShroudAlpha({playerX:0,playerY:100,camX:0,viewW:600}),0)
  assert.equal(backroomShroudAlpha({playerX:0,playerY:150,camX:0,viewW:600}),0)
  assert.equal(backroomShroudAlpha({playerX:400,playerY:150,camX:400,viewW:600}),1,'Warehouse behind north wall must stay shrouded')
  assert.equal(backroomShroudAlpha({playerX:-400,playerY:150,camX:-400,viewW:600}),1,'Warehouse west of corridor must stay shrouded')
  // Remote label shroud predicate matches fillRect(-62, 230, 892, 1600) => x in [-62, 830), y in [230, 1830).
  assert.equal(isBackroomShrouded({x:100,y:1310},1),true)
  assert.equal(isBackroomShrouded({x:829,y:1310},1),true)
  assert.equal(isBackroomShrouded({x:830,y:1310},1),false)
  assert.equal(isBackroomShrouded({x:100,y:225},1),false,'y=225 is above fillRect y=230')
  assert.equal(isBackroomShrouded({x:100,y:230},1),true)
  assert.equal(isBackroomShrouded({x:100,y:1829},1),true)
  assert.equal(isBackroomShrouded({x:100,y:1835},1),false,'y=1835 is below fillRect bottom y=1830')
  assert.equal(isBackroomShrouded({x:1450,y:1830},1),false,'Hall Pitch 0 peer must remain visible')
  assert.equal(isBackroomShrouded({x:2480,y:770},1),false,'Den peer must remain visible')
  assert.equal(isBackroomShrouded({x:100,y:1310},0.4),false)
})

test('HUD insets, chat timestamps, reduced-motion badge & Warehouse ball gate oracle (#27710, #27795, #27723, S8.14)',()=>{
  const view=computeLabelView(100,200,400,300,1,{top:80,bottom:120,left:10,right:10})
  assert.equal(view.top,200-150+80)
  assert.equal(view.bottom,200+150-120)
  // Oversized insets clamp inside viewport without inverting/overflowing.
  const clamped=computeLabelView(100,200,400,300,1,{top:400,bottom:400,left:300,right:300})
  assert.ok(clamped.left>=100-200&&clamped.right<=100+200&&clamped.left<=clamped.right)
  assert.ok(clamped.top>=200-150&&clamped.bottom<=200+150&&clamped.top<=clamped.bottom)
  assert.doesNotThrow(()=>computeLabelView(0,0,400,300,1,null))
  let t=10
  const tracker=createChatTimestamps(()=>t)
  tracker.markSubmit('m1',10)
  t=12;tracker.markEcho('m1')
  t=18;tracker.markPaint('m1')
  assert.deepEqual(tracker.summary(),{key:'m1',submitToEchoMs:2,echoToPaintMs:6,submitToPaintMs:8})
  tracker.markSubmit('x'.repeat(200),1)
  assert.equal(tracker.summary().key.length,64)
  tracker.markSubmit('a'.repeat(63)+'😀',2)
  const emojiKey=tracker.summary().key
  assert.ok(emojiKey.endsWith('😀'),'surrogate pair must not be split at 64-code-point cap')
  assert.equal(Array.from(emojiKey).length,64)
  // Pending submit FIFO matches by text and prunes expired dropped messages.
  const queue=[{key:'local:1',text:'lost',submitTs:100},{key:'local:2',text:'real',submitTs:600}]
  assert.equal(matchPendingSubmit(queue,'real',620)?.key,'local:2')
  assert.equal(matchPendingSubmit(queue,'lost',35000),null,'expired message must be pruned after TTL')
  const dup=[{key:'local:3',text:'hi',submitTs:1000},{key:'local:4',text:'hi',submitTs:1010}]
  assert.equal(matchPendingSubmit(dup,'hi',1030)?.key,'local:3')
  assert.equal(matchPendingSubmit(dup,'hi',1040)?.key,'local:4')
  // Top-anchored #motion-note extending below vh/2 stays a top inset in computeDomInsets.
  const insets=computeDomInsets({
    hudRect:{bottom:106},motionRect:{top:116,bottom:179,height:63},
    motionAnchor:'top',viewportH:320,
  })
  assert.equal(insets.top,179)
  assert.equal(insets.bottom,12)
  // Bottom-anchored #hint in short landscape (touch 844x390 & desktop 640x360) must not poison top inset.
  const touchLand=computeDomInsets({
    hudRect:{bottom:56},hintRect:{top:349,bottom:376},hintAnchor:'bottom',
    motionRect:{top:68,bottom:93,height:25},motionAnchor:'top',
    footRect:{top:256,height:116},viewportH:390,
  })
  assert.equal(touchLand.top,93)
  assert.equal(touchLand.bottom,134)
  const touchZ=Math.min(1.56,Math.max(0.88,Math.min(844/660,390/530)))
  const touchLv=computeLabelView(0,0,844/touchZ,390/touchZ,touchZ,touchLand)
  assert.ok((touchLv.bottom-touchLv.top)*touchZ>100,'844x390 touch usable label height must stay healthy')
  const deskLand=computeDomInsets({
    hudRect:{bottom:56},hintRect:{top:269,bottom:296,height:27},hintAnchor:' bottom ',
    motionRect:{top:68,bottom:93,height:25},motionAnchor:'top',
    keysRect:{top:322,height:28},viewportH:360,
  })
  assert.equal(deskLand.top,93)
  assert.equal(deskLand.bottom,91)
  const deskZ=Math.min(1.56,Math.max(0.88,Math.min(640/660,360/530)))
  const deskLv=computeLabelView(0,0,640/deskZ,360/deskZ,deskZ,deskLand)
  assert.ok((deskLv.bottom-deskLv.top)*deskZ>100,'640x360 desktop usable label height must stay healthy')
  // Explicit hintAnchor:'top' overrides vh/2 fallback; omitted hintAnchor falls back to vh/2; hintStyle is read; hidden zero-height hint ignored.
  assert.deepEqual(
    computeDomInsets({hudRect:{bottom:56},hintRect:{top:120,bottom:180,height:60},hintAnchor:'top',viewportH:320}),
    {top:180,bottom:12,left:6,right:6},
  )
  assert.deepEqual(
    computeDomInsets({hudRect:{bottom:56},hintRect:{top:75,bottom:102,height:27},viewportH:720}),
    {top:102,bottom:12,left:6,right:6},
  )
  assert.deepEqual(
    computeDomInsets({hudRect:{bottom:56},hintRect:{top:349,bottom:376,height:27},viewportH:390}),
    {top:56,bottom:41,left:6,right:6},
  )
  assert.deepEqual(
    computeDomInsets({hudRect:{bottom:56},hintRect:{top:349,bottom:376},hintAnchor:'   ',hintStyle:{getPropertyValue:k=>k==='--hint-anchor'?' bottom ':''},viewportH:390}),
    {top:56,bottom:41,left:6,right:6},
  )
  assert.deepEqual(
    computeDomInsets({hudRect:{bottom:56},hintRect:{top:349,bottom:376,height:0},hintAnchor:'top',viewportH:390}),
    {top:56,bottom:12,left:6,right:6},
  )
  assert.deepEqual(
    computeDomInsets({hudRect:{bottom:56},hintRect:{top:0,bottom:0},hintAnchor:'top',viewportH:390}),
    {top:56,bottom:12,left:6,right:6},
  )
  // bindPointerControl treats missing el.contains as outside on pointerup and exposes isActive().
  const listeners=new Map()
  const el={addEventListener:(k,fn)=>listeners.set(k,fn)}
  const ctrl=bindPointerControl(el)
  assert.equal(ctrl.isActive(),false)
  listeners.get('pointerdown')({pointerId:7,pointerType:'touch',target:el})
  assert.equal(ctrl.isActive(),true)
  assert.equal(ctrl.isHandled(),true)
  listeners.get('pointerup')({pointerId:7,target:{other:true}})
  assert.equal(ctrl.isActive(),false)
  assert.equal(ctrl.isHandled(),false,'missing el.contains with different target must clear pointerHandled')
  assert.equal(formatReducedMotionIndicator(null),'')
  assert.equal(formatReducedMotionIndicator({}),'')
  assert.match(formatReducedMotionIndicator({label:'heavy_intoxication'}),/heavy/i)
  const mainSrc=readFileSync(new URL('./main.mjs',import.meta.url),'utf8')
  assert.match(mainSrc,/\n\s*atmo\.draw\(\.\.\.scene\)/)
  assert.match(mainSrc,/if\(y\+h\/2>=220\)atmo\.effects\(\.\.\.scene\)/)
  assert.match(mainSrc,/p\.hue\?\?'',p\.palette\?\?''/)
  assert.match(mainSrc,/player\.color\?\?'',player\.hue\?\?'',player\.palette\?\?''/)
  assert.match(mainSrc,/sprites=art\(api,wake\)/)
})

test('faceImage onload wake oracle • falls back while decoding, wakes once on load (2nd arg & api.wake), ignores duplicate/stale/evicted/replaced & load/error races',async t=>{
  let clock=1000
  const images=[]
  t.mock.method(Date,'now',()=>clock)
  const descriptors=['DOMParser','XMLSerializer','Image'].map(k=>[k,Object.getOwnPropertyDescriptor(globalThis,k)])
  t.after(()=>{for(const [k,d] of descriptors){if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]}})
  globalThis.DOMParser=class{
    parseFromString(){
      return {documentElement:{
        querySelector:()=>({previousElementSibling:{localName:'g',hasAttribute:()=>true}}),
        replaceChildren(){},setAttribute(){},
      }}
    }
  }
  globalThis.XMLSerializer=class{serializeToString(){return '<svg></svg>'}}
  globalThis.Image=class{complete=false;naturalWidth=0;src='';onerror=null;onload=null;constructor(){images.push(this)}}
  const profiles={
    decodePortrait:()=>null,
    portraitFor:()=>({}),
    portraitSVG:()=>'<svg></svg>',
  }
  // 1) Explicit onReady callback (2nd arg): fallback until onload, wakes once, ignores duplicates & late onerror.
  let wakes=0,drawn=0
  const {avatar}=art({player:{id:'me'},profiles,online:()=>true},()=>{wakes++})
  const make=()=>recorder({drawImage:()=>drawn++})
  avatar(make().c,{id:'u-load',hue:40,palette:'soft',x:0,y:0})
  assert.equal(images.length,1)
  assert.equal(drawn,0,'incomplete Image must paint fallback instead of drawImage')
  assert.equal(wakes,0)
  const first=images[0]
  first.complete=true;first.naturalWidth=96
  first.onload()
  assert.equal(wakes,1,'head.onload must wake scheduler once')
  first.onload()
  assert.equal(wakes,1,'duplicate head.onload must be ignored')
  avatar(make().c,{id:'u-load',hue:40,palette:'soft',x:0,y:0})
  assert.equal(drawn,1,'subsequent repaint after onload must drawImage')
  // Late onerror after onload must not evict head or trigger retries after cooldown.
  first.onerror()
  clock+=2000
  avatar(make().c,{id:'u-load',hue:40,palette:'soft',x:0,y:0})
  assert.equal(images.length,1,'late onerror after onload must be ignored')
  assert.equal(drawn,2)

  // 2) onerror followed by late onload must NOT invoke onReady; retry replacement invalidates old head.
  avatar(make().c,{id:'u-race',hue:40,palette:'soft',x:0,y:0})
  const raced=images[1]
  raced.onerror()
  raced.complete=true;raced.naturalWidth=96
  raced.onload()
  assert.equal(wakes,1,'late onload after onerror must not wake scheduler')
  clock+=1500
  avatar(make().c,{id:'u-race',hue:40,palette:'soft',x:0,y:0})
  const retried=images[2]
  assert.notEqual(retried,raced)
  raced.onload()
  assert.equal(wakes,1,'replaced Image onload must not wake scheduler')
  retried.complete=true;retried.naturalWidth=96
  retried.onload()
  assert.equal(wakes,2,'active retried Image onload must wake scheduler once')

  // 3) Evicted (and same-key replaced) Image with settled===false firing onload later must NOT invoke onReady.
  avatar(make().c,{id:'u-evict',hue:10,palette:'soft',x:0,y:0})
  const evicted=images[3]
  // Fill the cache two frames later: a portrait drawn in this frame or the one before is never evicted.
  await null
  avatar(make().c,{id:'between-frames',x:0,y:0})
  await null
  for(let i=0;i<192;i++) avatar(make().c,{id:'filler-'+i,x:0,y:0})
  evicted.complete=true;evicted.naturalWidth=96
  evicted.onload()
  assert.equal(wakes,2,'evicted Image onload must not wake scheduler')
  const beforeRecreate=images.length
  avatar(make().c,{id:'u-evict',hue:10,palette:'soft',x:0,y:0})
  const recreated=images[beforeRecreate]
  assert.notEqual(recreated,evicted)
  // Stale evicted onerror (detached entry) must not wake or clobber replacement or schedule a retry.
  const beforeEvictErr=images.length
  evicted.onerror()
  clock+=2000
  avatar(make().c,{id:'u-evict',hue:10,palette:'soft',x:0,y:0})
  assert.equal(images.length,beforeEvictErr,'evicted Image onerror must not trigger retry on replacement')
  assert.equal(wakes,2,'evicted Image onerror must not wake scheduler')
  evicted.onload()
  assert.equal(wakes,2,'old same-key Image onload must not wake scheduler')
  recreated.complete=true;recreated.naturalWidth=96
  recreated.onload()
  assert.equal(wakes,3,'new active same-key Image onload must wake scheduler once')

  // 4) Backward-compatible 1-arg api.wake fallback preserving `this` binding (and non-function 2nd arg).
  const compatApi={player:{id:'me'},profiles,online:()=>true,woken:0,wake(){this.woken++}}
  const before=images.length
  const compat=art(compatApi)
  compat.avatar(make().c,{id:'u-compat',hue:90,palette:'bold',x:0,y:0})
  const compatImg=images[before]
  compatImg.complete=true;compatImg.naturalWidth=96
  assert.doesNotThrow(()=>compatImg.onload())
  compatImg.onload()
  assert.equal(compatApi.woken,1,'1-arg art({wake}) must preserve this and wake once on head.onload')
  const compatNonFnApi={player:{id:'me'},profiles,online:()=>true,woken:0,wake(){this.woken++}}
  const beforeNonFn=images.length
  const compatNonFn=art(compatNonFnApi,'not-a-fn')
  compatNonFn.avatar(make().c,{id:'u-compat-2',hue:90,palette:'bold',x:0,y:0})
  const compatNonFnImg=images[beforeNonFn]
  compatNonFnImg.complete=true;compatNonFnImg.naturalWidth=96
  assert.doesNotThrow(()=>compatNonFnImg.onload())
  assert.equal(compatNonFnApi.woken,1,'non-function 2nd arg must fall back to this-bound api.wake()')

  // 5) Retrying an existing non-oldest key at capacity 192 must NOT evict unrelated live entry k0.
  const capWakes=[]
  const capArt=art({player:{id:'me'},profiles,online:()=>true},()=>capWakes.push(1))
  const capStart=images.length
  for(let i=0;i<192;i++) capArt.avatar(make().c,{id:'k'+i,x:0,y:0})
  const k0Img=images[capStart]
  const k50Old=images[capStart+50]
  k50Old.onerror()
  clock+=1500
  const beforeK50Retry=images.length
  capArt.avatar(make().c,{id:'k50',x:0,y:0})
  assert.equal(images.length,beforeK50Retry+1,'k50 must retry after onerror + cooldown')
  const k50New=images[beforeK50Retry]
  const drawnBeforeK0=drawn
  k0Img.complete=true;k0Img.naturalWidth=96
  capArt.avatar(make().c,{id:'k0',x:0,y:0})
  assert.equal(images.length,beforeK50Retry+1,'retrying k50 at capacity 192 must NOT evict k0')
  assert.equal(drawn,drawnBeforeK0+1,'k0 original cached Image instance must remain intact')
  k0Img.onload()
  assert.equal(capWakes.length,1,'surviving k0 Image onload must still wake')
  k50Old.complete=true;k50Old.naturalWidth=96
  k50Old.onload()
  k50Old.onerror()
  assert.equal(capWakes.length,1,'replaced k50 old Image must not wake or clobber replacement')
  k50New.complete=true;k50New.naturalWidth=96
  k50New.onload()
  assert.equal(capWakes.length,2,'active retried k50 Image onload must wake once')
})

test('live api.skin & overrides oracle • avatar() and cabinet() read mutated, replaced, cleared, and late-assigned api.skin dynamically',()=>{
  const paintColors=(draw)=>{
    const rec=recorder()
    draw(rec.c)
    rec.balanced()
    return rec.paints
  }
  const hasAll=(paints,colors)=>colors.every(c=>paints.includes(c))
  const api={
    player:{id:'me'},
    people:()=>[],
    online:()=>true,
    skin:{neon:['#111111','#121212'],overrides:{coat:'#aa0001',trim:'#aa0002',skinTint:'#aa0003',ink:'#aa0004'}},
  }
  const {avatar,cabinet}=art(api)
  const drawMe=()=>paintColors(c=>avatar(c,{id:'me',x:0,y:0}))
  const drawCab=()=>paintColors(c=>cabinet(c,{x:0,y:0,game:{id:'g1',title:'Test'},facing:'south'}))

  assert.ok(hasAll(drawMe(),['#aa0001','#aa0002','#aa0003','#aa0004']))
  assert.ok(drawCab().some(c=>c==='#111111'||c==='#121212'))

  // In-place api.skin.overrides mutation (same cached avatar key).
  api.skin.overrides.coat='#bb0001'
  api.skin.overrides.trim='#bb0002'
  api.skin.overrides.skinTint='#bb0003'
  api.skin.overrides.ink='#bb0004'
  assert.ok(hasAll(drawMe(),['#bb0001','#bb0002','#bb0003','#bb0004']))

  // Replaced api.skin.overrides object.
  api.skin.overrides={coat:'#cc0001',trim:'#cc0002',skinTint:'#cc0003',ink:'#cc0004'}
  assert.ok(hasAll(drawMe(),['#cc0001','#cc0002','#cc0003','#cc0004']))

  // Replaced api.skin.neon array reflected in cabinet().
  api.skin.neon=['#33aa11','#33aa22']
  assert.ok(drawCab().some(c=>c==='#33aa11'||c==='#33aa22'))

  // Replaced api.skin object completely (both avatar() overrides and cabinet() neon).
  api.skin={neon:['#44bb11','#44bb22'],overrides:{coat:'#dd0001',trim:'#dd0002',skinTint:'#dd0003',ink:'#dd0004'}}
  assert.ok(hasAll(drawMe(),['#dd0001','#dd0002','#dd0003','#dd0004']))
  assert.ok(drawCab().some(c=>c==='#44bb11'||c==='#44bb22'))

  // Clearing overrides falls back to live neon (not stale cached sprite.primary/trim).
  api.skin={neon:['#55cc11','#55cc22']}
  const cleared=drawMe()
  assert.ok(!cleared.includes('#dd0001')&&!cleared.includes('#dd0002')&&!cleared.includes('#dd0003'))
  assert.ok(cleared.some(c=>c==='#55cc11'||c==='#55cc22'))

  // Late api.skin assignment when initially omitted at art(api) construction.
  const lateApi={player:{id:'late'},people:()=>[],online:()=>true}
  const late=art(lateApi)
  const beforeLate=paintColors(c=>late.avatar(c,{id:'late',x:0,y:0}))
  assert.ok(!beforeLate.includes('#ee0001'))
  lateApi.skin={neon:['#66dd11','#66dd22'],overrides:{coat:'#ee0001',trim:'#ee0002',skinTint:'#ee0003',ink:'#ee0004'}}
  assert.ok(hasAll(paintColors(c=>late.avatar(c,{id:'late',x:0,y:0})),['#ee0001','#ee0002','#ee0003','#ee0004']))
  assert.ok(paintColors(c=>late.cabinet(c,{x:0,y:0,game:{id:'g2',title:'Late'},facing:'south'})).some(c=>c==='#66dd11'||c==='#66dd22'))
})

test('p3 portrait parity oracle (Refs #27683) • avatar() decodes and renders both p2: and p3: variants via portraits.mjs without falling back',async t=>{
  const portraits=await import('../community/portraits.mjs')
  const descriptors=['DOMParser','XMLSerializer','Image'].map(k=>[k,Object.getOwnPropertyDescriptor(globalThis,k)])
  t.after(()=>{for(const [k,d] of descriptors){if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]}})

  const parsedSources=[]
  const serialized=[]
  globalThis.DOMParser=class{
    parseFromString(source,mime){
      assert.equal(mime,'image/svg+xml')
      parsedSources.push(source)
      // Verify the real SVG places the face <g transform="..."> directly before <g class="id-portrait-effect">.
      const match=/<g transform="([^"]+)">([\s\S]*?)<\/g><g class="id-portrait-effect">/.exec(source)
      assert.ok(match,'real portraitSVG must place a transformed face <g> immediately before .id-portrait-effect')
      const faceNode={
        localName:'g',
        hasAttribute:attr=>attr==='transform',
        transform:match[1],
      }
      return {
        documentElement:{
          querySelector:sel=>sel==='.id-portrait-effect'?{previousElementSibling:faceNode}:null,
          replaceChildren(node){this.child=node},
          setAttribute(){},
        },
      }
    }
  }
  globalThis.XMLSerializer=class{
    serializeToString(svg){
      const out=`<svg width="96" height="96"><g transform="${svg.child.transform}"></g></svg>`
      serialized.push(out)
      return out
    }
  }
  globalThis.Image=class{complete=true;naturalWidth=96;src=''}

  const decoded=[]
  let fallbackCalls=0
  const profiles={
    decodePortrait(v){decoded.push(v);return portraits.decodePortrait(v)},
    portraitFor(id){fallbackCalls++;return portraits.portraitFor(id)},
    portraitSVG:(...args)=>portraits.portraitSVG(...args),
  }

  const p2Variant=portraits.encodePortrait(portraits.portraitFor('u-p2-test',1))
  const p3Variant=portraits.encodePortrait(portraits.portraitV3('u-p3-test',2))
  assert.match(p2Variant,/^p2:[0-9a-z]{8}$/)
  assert.match(p3Variant,/^p3:[0-9a-z]{10}$/)

  const drawn=[]
  const {avatar}=art({player:{id:'me'},profiles,online:()=>true})
  avatar(recorder({drawImage:(...args)=>drawn.push(args)}).c,{id:'u-p2-test',avatar:p2Variant,x:0,y:0})
  avatar(recorder({drawImage:(...args)=>drawn.push(args)}).c,{id:'u-p3-test',avatar:p3Variant,x:0,y:0})

  assert.deepEqual(decoded,[p2Variant,p3Variant],'both p2: and p3: variants must be passed to decodePortrait')
  assert.equal(fallbackCalls,0,'valid p2: and p3: variants must not fall back to portraitFor')
  assert.equal(parsedSources.length,2)
  assert.equal(serialized.length,2)
  assert.equal(drawn.length,2,'both p2: and p3: portraits must draw via drawImage')
  assert.ok(parsedSources[1].includes('id-portrait-trim'),'p3 SVG must include edition-3 trim group')
})

test('Peer tell oracle • flushed cheeks, stronger sway and a stationary heavy marker in still mode',t=>{
  let now=2000
  t.mock.method(Date,'now',()=>now)
  const draw=(drunk,still=false)=>{
    const {avatar}=art({player:{id:'me'},online:()=>true,stage:()=>({still})})
    const rec=recorder()
    avatar(rec.c,{id:'peer',x:40,y:50,drunk,emote:'',color:'#114488'})
    rec.balanced()
    return rec
  }
  const sober=draw(0),warm=draw(.3),heavy=draw(.9)
  assert.ok(!sober.paints.includes('#ff6e78'))
  assert.ok(warm.paints.includes('#ff6e78'))
  assert.ok(!warm.paints.includes('#ffe883'))
  assert.ok(heavy.paints.includes('#ffe883'))
  const sway=p=>Math.abs(p.rotates[0]-sober.rotates[0])
  assert.ok(sway(warm)>0&&sway(heavy)>sway(warm))
  // The base sprite has fixed arm rotations even in still mode.
  const neutral=draw(0,true).rotates
  for(const time of [2000,2750]){
    now=time
    const still=draw(.9,true)
    assert.ok(still.paints.includes('#ffe883'))
    assert.deepEqual(still.rotates,neutral)
  }
})

import {movement} from './play.mjs'
test('Walk oracle • each grounded step advances opposite boots and stops at a wall',()=>{
  const player={id:'me',x:500,y:2000,face:1}
  const feet=movement(player),{avatar}=art({player,online:()=>true})
  const phase=[]
  for(let i=0;i<120;i++){
    feet.step(1/60,{x:1,y:0},[{kind:'wall',solid:true,x:670,y:2000,w:20,h:300}])
    const boots=[]
    const {c}=recorder({fillRect(x,y,w,h){if(w===10&&h===5)boots.push(y)}})
    avatar(c,{...player,stride:feet.stride()})
    if(player.moving)phase.push(boots[0]-boots[1])
  }
  assert.ok(Math.min(...phase)<=-6&&Math.max(...phase)>=6)
  assert.equal(player.moving,false)
  const previous=feet.stride()
  feet.step(1/60,{x:1,y:0},[{kind:'wall',solid:true,x:670,y:2000,w:20,h:300}])
  assert.equal(feet.stride(),previous)
})

test('Walk oracle • reduced motion keeps leg swing and stuck sit clears on travel (#37162)',()=>{
  const player={id:'me',x:500,y:2000,face:1,emote:'sit',seat:{x:500,y:2000}}
  const feet=movement(player)
  const {avatar}=art({player,online:()=>true,stage:()=>({still:true})})
  const phase=[]
  for(let i=0;i<60;i++){
    feet.step(1/60,{x:1,y:0},[])
    const boots=[]
    const {c}=recorder({fillRect(x,y,w,h){if(w===10&&h===5)boots.push(y)}})
    avatar(c,{...player,stride:feet.stride()})
    if(player.moving)phase.push(boots[0]-boots[1])
  }
  assert.equal(player.emote,'')
  assert.ok(Math.min(...phase)<0&&Math.max(...phase)>0)
})

function portraitGlobals(t,ImageClass){
  const descriptors=['DOMParser','XMLSerializer','Image'].map(k=>[k,Object.getOwnPropertyDescriptor(globalThis,k)])
  t.after(()=>{for(const [k,d] of descriptors){if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]}})
  globalThis.DOMParser=class{
    parseFromString(){
      return {documentElement:{
        querySelector:()=>({previousElementSibling:{localName:'g',hasAttribute:()=>true}}),
        replaceChildren(){},setAttribute(){},
      }}
    }
  }
  globalThis.XMLSerializer=class{serializeToString(){return '<svg></svg>'}}
  globalThis.Image=ImageClass
  return {decodePortrait:()=>null,portraitFor:()=>({}),portraitSVG:()=>'<svg></svg>'}
}

test('#27938 crowd oracle • 197 visible actors decode once and settle instead of re-decoding every frame',async t=>{
  const images=[]
  const profiles=portraitGlobals(t,class{complete=false;naturalWidth=0;src='';onerror=null;onload=null;constructor(){images.push(this)}})
  let wakes=0
  const {avatar}=art({player:{id:'me'},profiles,online:()=>true},()=>{wakes++})
  const crowd=Array.from({length:197},(_,i)=>({id:'u-'+i,hue:i%360,palette:'soft',x:i,y:0}))
  const draw=()=>{for(const p of crowd) avatar(recorder().c,p)}
  draw()
  assert.equal(images.length,197,'each visible actor decodes once')
  for(const img of images){img.complete=true;img.naturalWidth=96;img.onload()}
  assert.equal(wakes,197)
  for(let frame=0;frame<3;frame++){await null;draw()}
  assert.equal(images.length,197,'later frames reuse every decoded face')
  assert.equal(wakes,197,'no further wakes once the crowd is decoded')
  // A newcomer while the crowd is still on screen evicts none of it.
  await null
  for(let i=0;i<10;i++) avatar(recorder().c,{id:'late-'+i,x:0,y:0})
  await null
  let before=images.length
  draw()
  assert.equal(images.length,before,'faces drawn in the previous frame are never evicted')
  // After the crowd is gone for two frames, newcomers shrink the cache back to
  // its cap. A returning crowd decodes again once, then settles.
  for(let frame=0;frame<2;frame++){await null;avatar(recorder().c,{id:'late-0',x:0,y:0})}
  await null
  for(let i=0;i<30;i++) avatar(recorder().c,{id:'new-'+i,x:0,y:0})
  await null
  draw()
  assert.ok(images.length>before,'a crowd that left is decoded again when it returns')
  for(let frame=0;frame<3;frame++){
    await null
    before=images.length
    draw()
    assert.equal(images.length,before,'then the returning crowd settles')
  }
})

test('#27938 key oracle • a separator inside an id or variant cannot alias another portrait',t=>{
  const images=[]
  const profiles=portraitGlobals(t,class{complete=true;naturalWidth=96;src='';constructor(){images.push(this)}})
  const {avatar}=art({player:{id:'me'},profiles,online:()=>true})
  avatar(recorder().c,{id:'u|p2:a',avatar:'p2:b',x:0,y:0})
  avatar(recorder().c,{id:'u',avatar:'p2:a|p2:b',x:0,y:0})
  assert.equal(images.length,2)
})

test('#27938 decode oracle • an empty load fails and retries; a backwards clock still retries; handlers precede src',t=>{
  let clock=10000
  t.mock.method(Date,'now',()=>clock)
  const images=[]
  let failSync=false
  const profiles=portraitGlobals(t,class{
    complete=false;naturalWidth=0;onerror=null;onload=null;_src=''
    constructor(){images.push(this)}
    get src(){return this._src}
    set src(v){this._src=v;if(failSync&&this.onerror)this.onerror()}
  })
  let wakes=0
  const {avatar}=art({player:{id:'me'},profiles,online:()=>true},()=>{wakes++})
  // A load with no decoded pixels counts as a failure: no wake, a retry after the delay.
  avatar(recorder().c,{id:'u-empty',x:0,y:0})
  images[0].complete=true
  images[0].onload()
  assert.equal(wakes,0,'an empty decode must not wake the scheduler')
  avatar(recorder().c,{id:'u-empty',x:0,y:0})
  assert.equal(images.length,1,'no retry before the delay')
  clock+=1000
  avatar(recorder().c,{id:'u-empty',x:0,y:0})
  assert.equal(images.length,2,'retry once the delay has passed')
  // The clock moves back an hour after a failure: the retry still happens.
  images[1].onerror()
  clock-=3600000
  avatar(recorder().c,{id:'u-empty',x:0,y:0})
  assert.equal(images.length,3,'a backwards clock must not postpone the retry for an hour')
  assert.ok(images[2].src.startsWith('data:image/svg+xml'),'src is set')
  // A browser that fails synchronously when src is set still reaches onerror.
  failSync=true
  avatar(recorder().c,{id:'u-sync',x:0,y:0})
  const sync=images[3]
  clock+=1000
  avatar(recorder().c,{id:'u-sync',x:0,y:0})
  assert.notEqual(images[4],undefined,'the synchronous error was recorded and retried')
  assert.notEqual(images[4],sync)
})
