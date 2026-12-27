import test from 'node:test'
import assert from 'node:assert/strict'
import {controlBox,actionLabel,stickVector,touchControls,layoutControls} from './touch.mjs'

function pad(settings={}){
  const joy={x:0,y:0},events=[],listeners={},items={}
  let allowed=true
  for(const [id,x,y] of [['controls',0,0],['stick',0,0],['run',200,0],['jump',200,120],['act',320,80]]){
    const classes=new Set(),captures=new Set()
    items[id]={
      dataset:{},classes,captures,firstElementChild:{style:{}},lastElementChild:{},
      setAttribute(k,v){this[k]=v},
      classList:{add:k=>classes.add(k),remove:k=>classes.delete(k),toggle:(k,v)=>v?classes.add(k):classes.delete(k)},
      getBoundingClientRect:()=>({left:x,top:y,right:x+100,bottom:y+100,width:100,height:100}),
      hasPointerCapture:n=>captures.has(n),setPointerCapture:n=>captures.add(n),
      releasePointerCapture:n=>captures.delete(n),
      send(type,pointerId=1,dx=0,dy=0){
        this['on'+type]({type,pointerId,clientX:x+50+dx,clientY:y+50+dy,button:0,preventDefault(){}})
        if(type==='pointercancel'||type==='pointerup')captures.delete(pointerId)
      },
    }
  }
  const removed=[]
  const doc={
    defaultView:{
      addEventListener:(key,fn)=>{listeners[key]=fn},
      removeEventListener:(key,fn)=>{if(listeners[key]===fn){delete listeners[key];removed.push(key)}},
    },
    getElementById:id=>items[id],
  }
  const inputs=touchControls({doc,joy,settings,log:(_,entry)=>events.push(entry),
    enabled:()=>allowed,jump:()=>events.push({action:'jump',fast:inputs.running()}),act:()=>events.push({action:'use'})})
  return {...items,...inputs,joy,events,listeners,removed,disable:()=>{allowed=false}}
}

test('thumbstick has a dead zone, gradual response and a bounded diagonal',()=>{
  assert.deepEqual(stickVector(2,-4,50),{x:0,y:0,edge:false})
  const partial=stickVector(-15,0,50)
  assert.ok(partial.x>-.5&&partial.x<-.2)
  const {x,y,edge}=stickVector(-300,400,60)
  assert.ok(Math.abs(Math.hypot(x,y)-1)<1e-9)
  assert.ok(x<0&&y>0&&edge)
  assert.equal(stickVector(1,4,0).edge,false)
})
test('second thumb slides from Run into Jump without stopping the first thumb',()=>{
  const p=pad()
  p.stick.send('pointerdown',1,40,0)
  p.stick.send('pointerdown',3,-30,0)
  p.stick.send('pointerup',3)
  assert.equal(p.joy.x,1)
  p.run.send('pointerdown',2)
  p.run.send('pointermove',2,0,120)
  p.run.send('pointermove',2,0,119)
  assert.deepEqual(p.events.filter(e=>e.action==='jump'),[{action:'jump',fast:true}])
  p.stick.send('lostpointercapture',1)
  assert.equal(p.joy.x,0)
  assert.ok(p.running())
  p.run.send('pointercancel',2)
  assert.ok(!p.running())
  assert.equal(p.run['aria-pressed'],'false')
  assert.deepEqual(p.events.filter(e=>e.key==='shift').map(e=>e.phase),['down','up'])
})
test('edge mode uses hysteresis and honors independent hold on sprint',()=>{
  const p=pad({runMode:'edge'})
  p.stick.send('pointerdown',1,20)
  assert.equal(p.running(),false)
  p.stick.send('pointermove',1,45)
  assert.ok(p.running())
  p.stick.send('pointermove',1,40)
  assert.ok(p.running())
  p.stick.send('pointermove',1,20)
  assert.ok(!p.running())
  p.run.send('pointerdown',2)
  p.stick.send('pointermove',1,49)
  p.stick.send('pointerup',1)
  assert.ok(p.running())
  p.run.send('pointerup',2)
  assert.ok(!p.running())
})
test('toggle, interrupted drag, layout changes and page lifecycle reset cleanly',()=>{
  const p=pad({runMode:'toggle',showPad:'off',controlSize:'large',leftHanded:true})
  assert.deepEqual(p.controls.dataset,{mode:'toggle',hand:'left',size:'large',pad:'off'})
  p.run.send('pointerdown')
  p.run.onlostpointercapture({type:'lostpointercapture',target:{},pointerId:1})
  p.run.send('pointercancel')
  assert.ok(!p.running())
  p.run.send('pointerdown')
  p.run.onlostpointercapture({type:'lostpointercapture',target:{},pointerId:1})
  p.run.send('pointerup')
  p.run.onclick({detail:1})
  assert.ok(p.running())
  p.listeners.pagehide()
  assert.ok(!p.running())
  p.configure({controlSize:42,showPad:'never',leftHanded:'yes'})
  assert.deepEqual(p.controls.dataset,{mode:'hold',hand:'right',size:'normal',pad:'auto'})
  p.run.send('pointerdown',1)
  p.stick.send('pointerdown',2,-45)
  p.listeners.resize()
  assert.deepEqual(p.joy,{x:0,y:0})
  assert.equal(p.stick.captures.size+p.run.captures.size,0)
  assert.ok(!p.running())
  p.stick.send('pointermove',2,-45)
  assert.equal(p.joy.x,0)
})
test('touch and keyboard activate once, with no actions after modal or tube takeover',()=>{
  const p=pad()
  p.act.send('pointerdown')
  p.act.send('pointerup',1,180,0)
  assert.deepEqual(p.events,[])
  p.act.send('pointerdown')
  p.act.send('pointerup')
  p.act.onclick({detail:1})
  p.jump.send('pointerdown')
  p.jump.send('pointerup')
  p.jump.onclick({detail:1})
  p.act.onclick({detail:0})
  p.jump.onclick({detail:0})
  assert.deepEqual(p.events.map(e=>e.action),['use','jump','use','jump'])
  p.act.send('pointerdown')
  p.context(null,false,true)
  p.act.send('pointerup')
  assert.ok(p.act.disabled)
  p.stick.send('pointerdown',2,-40)
  assert.equal(p.joy.x,-1,'can still steer against a tube approach')
  p.context({kind:'chair'},false,false)
  assert.equal(p.joy.x,0)
  assert.equal(p.events.filter(e=>e.action==='use').length,2)
  assert.equal(p.act.lastElementChild.textContent,'Sit')
  p.disable()
  p.act.onclick({detail:0})
  assert.equal(p.events.filter(e=>e.action==='use').length,2)
  assert.equal(actionLabel({kind:'chair'},true,false),'Stand')
  assert.equal(actionLabel({kind:'cabinet'},false,false),'Play')
  assert.equal(actionLabel(null,false,false,true),'Kick')
})
test('oracle: runMode edge hides the redundant #run button in touch.mjs and hotel.css, keeps #hint below #hud, and leaves no inline <style> in index.html',async()=>{
  const {readFileSync}=await import('node:fs')
  const p=pad({runMode:'edge'})
  assert.equal(p.run.hidden,true)
  assert.equal(p.controls.dataset.mode,'edge')
  p.configure({runMode:'hold'})
  assert.equal(p.run.hidden,false)
  p.configure({runMode:'toggle'})
  assert.equal(p.run.hidden,false)
  p.configure({runMode:'edge'})
  assert.equal(p.run.hidden,true)
  const html=readFileSync(new URL('./index.html',import.meta.url),'utf8')
  const css=readFileSync(new URL('./hotel.css',import.meta.url),'utf8')
  const sw=readFileSync(new URL('./sw.mjs',import.meta.url),'utf8')
  assert.doesNotMatch(html,/<style\b/i)
  assert.match(html,/<link\b[^>]*rel=["']stylesheet["'][^>]*href=["'](?:\.\/)?hotel\.css["']/)
  assert.ok(sw.includes("'hotel.css'"))
  assert.doesNotMatch(sw,/shop-server\.mjs/)
  assert.match(css,/footer\[data-mode="edge"\]\s*#run\s*\{\s*display:\s*none/)
  assert.match(css,/#hint\s*\{[^}]*top:\s*calc\(max\(12px,\s*env\(safe-area-inset-top\)\)\s*\+\s*60px\)/)
  const wideHint=css.indexOf('max-width: min(calc(100vw - 24px), 420px);')
  const touchLand=css.indexOf('@media (orientation: landscape) and (max-height: 520px) and (hover: none) and (pointer: coarse)')
  assert.ok(wideHint!==-1&&touchLand!==-1&&wideHint<touchLand,'wide #hint max-width must precede touch-landscape cap')
  assert.equal(css.indexOf('max-width: min(calc(100vw - 24px), 420px);',touchLand),-1,'wide #hint max-width must not appear after touch-landscape cap')
})


test('oracle: identical walk, run and sprint bands in all directions, release clears sprint',()=>{
  for(const [x,y] of [[0,1],[0,-1],[-1,0],[1,0]]){
    const p=pad({runMode:'edge'})
    p.stick.send('pointerdown',1,x*16,y*16)
    assert.ok(!p.running())
    for(const [distance,sprint] of [[34,false],[45,true],[33,false]]){
      p.stick.send('pointermove',1,x*distance,y*distance)
      assert.equal(p.running(),true)
      assert.equal(p.sprinting(),sprint)
    }
    p.stick.send('pointerup',1)
    assert.ok(!p.running()&&!p.sprinting())
  }
})
test('oracle: resized controls remain reachable with clearance at screen edges',()=>{
  for(const [w,h] of [[320,568],[740,320],[390,780]])
    for(const id of ['stick','act','jump','run'])
      for(const n of [-1,0,.5,1,2]){
        const b=controlBox(id,{x:n,y:n,size:500},w,h)
        assert.ok(b.left>=12&&b.left+b.size<=w-12&&b.top>=84)
        assert.ok(b.top+b.size<=h-(id==='stick'?32:16))
      }
})
test('An action touch opens its panel once without forwarding a tap into it',()=>{
  const p=pad()
  let prevented=0
  const tap={cancelable:true,preventDefault(){prevented++}}
  p.act.ontouchstart(tap)
  assert.equal(prevented,0)
  p.act.send('pointerdown',3)
  p.act.ontouchstart({...tap,cancelable:false})
  assert.equal(prevented,0)
  p.act.ontouchstart(tap)
  assert.equal(prevented,1)
  p.act.send('pointerup',3)
  assert.deepEqual(p.events,[{action:'use'}])
  p.act.onclick({detail:0})
  assert.deepEqual(p.events,[{action:'use'},{action:'use'}])
})
test('window blur releases active controls, destroy unregisters listeners, and controlBox guards invalid inputs',()=>{
  const p=pad({runMode:'hold'})
  p.stick.send('pointerdown',1,40,0)
  p.run.send('pointerdown',2)
  assert.equal(p.joy.x,1)
  assert.ok(p.running())
  p.listeners.blur()
  assert.deepEqual(p.joy,{x:0,y:0})
  assert.ok(!p.running())
  p.stick.send('pointerdown',3,-40,0)
  p.destroy()
  assert.deepEqual(p.joy,{x:0,y:0})
  assert.deepEqual(p.removed.sort(),['blur','pagehide','resize'])
  const fallback=controlBox('stick',null,Number.NaN,0)
  assert.ok(Number.isFinite(fallback.left)&&Number.isFinite(fallback.top)&&fallback.size>=1)
})

test('oracle: touchControls tolerates throwing setPointerCapture and releasePointerCapture with lazy fallback cleanup',()=>{
  const p=pad({runMode:'hold'})
  p.stick.setPointerCapture=()=>{throw Object.assign(new Error('No active pointer'),{name:'NotFoundError'})}
  p.run.setPointerCapture=()=>{throw Object.assign(new Error('No active pointer'),{name:'NotFoundError'})}
  p.stick.hasPointerCapture=()=>true
  p.stick.releasePointerCapture=()=>{throw new Error('Detached node')}
  // Steer engages even when setPointerCapture throws, and off-element pointerup releases it cleanly.
  p.stick.send('pointerdown',7,40,0)
  assert.equal(p.joy.x,1)
  assert.equal(typeof p.listeners.pointerup,'function')
  p.listeners.pointerup({type:'pointerup',pointerId:7})
  assert.deepEqual(p.joy,{x:0,y:0})
  assert.equal(p.listeners.pointerup,undefined)
  // Throwing releasePointerCapture during release() does not abort cleanup of remaining controls.
  p.stick.send('pointerdown',9,40,0)
  p.run.send('pointerdown',8)
  assert.equal(p.joy.x,1)
  assert.equal(p.running(),true)
  assert.doesNotThrow(()=>p.release())
  assert.deepEqual(p.joy,{x:0,y:0})
  assert.equal(p.running(),false)
})

test('oracle: layoutControls drag works and cleans up cleanly even when dot.setPointerCapture throws',t=>{
  const prevDoc=globalThis.document
  const prevWin=globalThis.window
  const prevInnerW=globalThis.innerWidth
  const prevInnerH=globalThis.innerHeight
  const winListeners=new Map()
  const addWin=(type,fn)=>{
    if(!winListeners.has(type))winListeners.set(type,new Set())
    winListeners.get(type).add(fn)
  }
  const remWin=(type,fn)=>{winListeners.get(type)?.delete(fn)}
  const dispatchWin=(type,ev)=>{for(const fn of [...(winListeners.get(type)||[])])fn(ev)}
  const makeNode=(tag)=>{
    const node={
      tagName:tag.toUpperCase(),
      style:{setProperty(k,v){this[k]=v}},
      children:[],
      attributes:new Map(),
      setAttribute(k,v){this.attributes.set(k,String(v))},
      removeAttribute(k){if(k==='style')this.style={setProperty(sk,sv){this[sk]=sv}};this.attributes.delete(k)},
      append(...els){this.children.push(...els)},
      remove(){},
      showModal(){this.open=true},
      close(){this.open=false;this.onclose?.()},
      getBoundingClientRect(){
        const l=parseFloat(this.style.left)||20
        const top=parseFloat(this.style.top)||120
        const w=parseFloat(this.style.width)||104
        return {left:l,top,width:w,height:w,right:l+w,bottom:top+w}
      },
      setPointerCapture(){throw Object.assign(new Error('Capture refused'),{name:'NotFoundError'})},
      hasPointerCapture(){return false},
      releasePointerCapture(){throw new Error('Release refused')},
    }
    return node
  }
  const byId=Object.fromEntries(['stick','jump','act','run'].map((id,i)=>{
    const n=makeNode('div')
    n.style.left=(20+i*120)+'px';n.style.top='120px';n.style.width='80px'
    return [id,n]
  }))
  const body=makeNode('body')
  globalThis.innerWidth=800
  globalThis.innerHeight=600
  globalThis.window={addEventListener:addWin,removeEventListener:remWin}
  globalThis.document={
    body,
    getElementById:id=>byId[id],
    createElement:makeNode,
  }
  t.after(()=>{
    if(prevDoc===undefined)delete globalThis.document;else globalThis.document=prevDoc
    if(prevWin===undefined)delete globalThis.window;else globalThis.window=prevWin
    if(prevInnerW===undefined)delete globalThis.innerWidth;else globalThis.innerWidth=prevInnerW
    if(prevInnerH===undefined)delete globalThis.innerHeight;else globalThis.innerHeight=prevInnerH
  })

  let saved=null
  const api={local:(_,d)=>d,save:(_,v)=>{saved=v}}
  const ctl=layoutControls(api,{leftHanded:false,runMode:'hold'})
  ctl.edit()
  const modal=body.children.at(-1)
  const stickDot=modal.children.find(c=>c.textContent==='Joystick')
  const beforeLeft=parseFloat(stickDot.style.left)
  stickDot.onpointerdown({pointerId:5,clientX:beforeLeft+10,clientY:130})
  dispatchWin('pointermove',{pointerId:5,clientX:beforeLeft+160,clientY:240})
  const afterLeft=parseFloat(stickDot.style.left)
  assert.ok(afterLeft>beforeLeft+50,'dragging dot must move it even when setPointerCapture throws')
  dispatchWin('pointerup',{pointerId:5})
  assert.equal(winListeners.get('pointermove')?.size??0,0,'window pointermove fallback removed on pointerup')
  assert.equal(winListeners.get('pointerup')?.size??0,0,'window pointerup fallback removed on pointerup')
  const saveBtn=modal.children[0].children.find(c=>c.textContent==='Save')
  saveBtn.onclick()
  assert.ok(saved&&Number.isFinite(saved.stick.x)&&Number.isFinite(saved.stick.y))
})

test('regression: touchControls handles missing (undefined) setPointerCapture via doc.defaultView fallback and cleans up on destroy()',()=>{
  const joy={x:0,y:0},events=[],items={}
  const winListeners=new Map()
  const addWin=(key,fn)=>{
    if(!winListeners.has(key))winListeners.set(key,new Set())
    winListeners.get(key).add(fn)
  }
  const remWin=(key,fn)=>{winListeners.get(key)?.delete(fn)}
  const dispatchWin=(key,ev)=>{for(const fn of [...(winListeners.get(key)||[])])fn(ev)}
  for(const [id,x,y] of [['controls',0,0],['stick',0,0],['run',200,0],['jump',200,120],['act',320,80]]){
    const classes=new Set()
    items[id]={
      dataset:{},classes,firstElementChild:{style:{}},lastElementChild:{},
      setAttribute(k,v){this[k]=v},
      classList:{add:k=>classes.add(k),remove:k=>classes.delete(k),toggle:(k,v)=>v?classes.add(k):classes.delete(k)},
      getBoundingClientRect:()=>({left:x,top:y,right:x+100,bottom:y+100,width:100,height:100}),
      // Intentionally omit setPointerCapture / hasPointerCapture / releasePointerCapture.
      send(type,pointerId=1,dx=0,dy=0){
        this['on'+type]({type,pointerId,clientX:x+50+dx,clientY:y+50+dy,button:0,preventDefault(){}})
      },
    }
  }
  const doc={
    defaultView:{addEventListener:addWin,removeEventListener:remWin},
    getElementById:id=>items[id],
  }
  const inputs=touchControls({doc,joy,settings:{runMode:'hold'},log:(_,entry)=>events.push(entry),
    enabled:()=>true,jump:()=>{},act:()=>{}})

  // Engage stick and run without setPointerCapture -> doc.defaultView fallbacks must install.
  items.stick.send('pointerdown',11,40,0)
  items.run.send('pointerdown',12)
  assert.equal(joy.x,1)
  assert.equal(inputs.running(),true)
  assert.equal(winListeners.get('pointerup')?.size??0,2,'fallback pointerup must register when setPointerCapture is undefined')
  assert.equal(winListeners.get('pointercancel')?.size??0,2,'fallback pointercancel must register when setPointerCapture is undefined')

  // Off-element window pointerup releases stick and run independently.
  dispatchWin('pointerup',{type:'pointerup',pointerId:11})
  assert.deepEqual(joy,{x:0,y:0})
  assert.equal(inputs.running(),true)
  assert.equal(winListeners.get('pointerup')?.size??0,1)
  dispatchWin('pointercancel',{type:'pointercancel',pointerId:12})
  assert.equal(inputs.running(),false)
  assert.equal(winListeners.get('pointerup')?.size??0,0)
  assert.equal(winListeners.get('pointercancel')?.size??0,0)

  // Starting controls again and calling destroy() cleans up all fallback and lifecycle listeners.
  items.stick.send('pointerdown',13,-40,0)
  items.run.send('pointerdown',14)
  assert.equal(joy.x,-1)
  assert.equal(inputs.running(),true)
  inputs.destroy()
  assert.deepEqual(joy,{x:0,y:0})
  assert.equal(inputs.running(),false)
  assert.equal(winListeners.get('pointerup')?.size??0,0)
  assert.equal(winListeners.get('pointercancel')?.size??0,0)
  assert.equal(winListeners.get('blur')?.size??0,0)
  assert.equal(winListeners.get('pagehide')?.size??0,0)
  assert.equal(winListeners.get('resize')?.size??0,0)
})

test('regression: layoutControls drags cleanly and removes window listeners on pointerup and modal.onclose when setPointerCapture is undefined',t=>{
  const prevDoc=globalThis.document
  const prevWin=globalThis.window
  const prevInnerW=globalThis.innerWidth
  const prevInnerH=globalThis.innerHeight
  const winListeners=new Map()
  const addWin=(type,fn)=>{
    if(!winListeners.has(type))winListeners.set(type,new Set())
    winListeners.get(type).add(fn)
  }
  const remWin=(type,fn)=>{winListeners.get(type)?.delete(fn)}
  const dispatchWin=(type,ev)=>{for(const fn of [...(winListeners.get(type)||[])])fn(ev)}
  const makeNode=(tag)=>({
    tagName:tag.toUpperCase(),
    style:{setProperty(k,v){this[k]=v}},
    children:[],
    attributes:new Map(),
    setAttribute(k,v){this.attributes.set(k,String(v))},
    removeAttribute(k){if(k==='style')this.style={setProperty(sk,sv){this[sk]=sv}};this.attributes.delete(k)},
    append(...els){this.children.push(...els)},
    remove(){},
    showModal(){this.open=true},
    close(){this.open=false;this.onclose?.()},
    getBoundingClientRect(){
      const l=parseFloat(this.style.left)||20
      const top=parseFloat(this.style.top)||120
      const w=parseFloat(this.style.width)||104
      return {left:l,top,width:w,height:w,right:l+w,bottom:top+w}
    },
    // Intentionally omit setPointerCapture / hasPointerCapture / releasePointerCapture.
  })
  const byId=Object.fromEntries(['stick','jump','act','run'].map((id,i)=>{
    const n=makeNode('div')
    n.style.left=(20+i*120)+'px';n.style.top='120px';n.style.width='80px'
    return [id,n]
  }))
  const body=makeNode('body')
  globalThis.innerWidth=800
  globalThis.innerHeight=600
  globalThis.window={addEventListener:addWin,removeEventListener:remWin}
  globalThis.document={body,getElementById:id=>byId[id],createElement:makeNode}
  t.after(()=>{
    if(prevDoc===undefined)delete globalThis.document;else globalThis.document=prevDoc
    if(prevWin===undefined)delete globalThis.window;else globalThis.window=prevWin
    if(prevInnerW===undefined)delete globalThis.innerWidth;else globalThis.innerWidth=prevInnerW
    if(prevInnerH===undefined)delete globalThis.innerHeight;else globalThis.innerHeight=prevInnerH
  })

  const ctl=layoutControls({local:(_,d)=>d,save(){}},{leftHanded:false,runMode:'hold'})
  ctl.edit()
  const modal=body.children.at(-1)
  const stickDot=modal.children.find(c=>c.textContent==='Joystick')
  const beforeLeft=parseFloat(stickDot.style.left)

  // Drag 1: moves dot via window pointermove and cleans up on window pointerup.
  stickDot.onpointerdown({pointerId:21,clientX:beforeLeft+10,clientY:130})
  assert.equal(winListeners.get('pointermove')?.size??0,1,'window pointermove fallback must install when setPointerCapture is undefined')
  dispatchWin('pointermove',{pointerId:21,clientX:beforeLeft+180,clientY:240})
  const afterLeft=parseFloat(stickDot.style.left)
  assert.ok(afterLeft>beforeLeft+50,'dragging dot must move it when setPointerCapture is undefined')
  dispatchWin('pointerup',{pointerId:21})
  assert.equal(winListeners.get('pointermove')?.size??0,0)
  assert.equal(winListeners.get('pointerup')?.size??0,0)
  assert.equal(winListeners.get('pointercancel')?.size??0,0)

  // Drag 2: closing modal mid-drag cleans up all window drag listeners via modal.onclose.
  stickDot.onpointerdown({pointerId:22,clientX:afterLeft+10,clientY:240})
  assert.equal(winListeners.get('pointermove')?.size??0,1)
  modal.close()
  assert.equal(winListeners.get('pointermove')?.size??0,0,'modal.onclose must remove window pointermove fallback')
  assert.equal(winListeners.get('pointerup')?.size??0,0,'modal.onclose must remove window pointerup fallback')
  assert.equal(winListeners.get('pointercancel')?.size??0,0,'modal.onclose must remove window pointercancel fallback')
})



test('oracle: custom controls clear the shortcuts, editor and phone cutouts',()=>{
  const margins={left:48,right:36,top:116,dock:68}
  for(const [w,h] of [[740,320],[390,844]])
    for(const id of ['stick','jump','act','run'])
      for(const n of [0,.5,1]){
        const b=controlBox(id,{x:n,y:n,size:190},w,h,margins)
        assert.ok(b.left>=48&&b.left+b.size<=w-36)
        assert.ok(b.top>=116&&b.top+b.size<=h-68-(id==='stick'?32:16))
        assert.ok(b.size>=44)
      }
})
