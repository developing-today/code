import test from 'node:test'
import assert from 'node:assert/strict'
import {cameraFrame,watchInsets} from './camera.mjs'
import {floor,spawn} from './floor.mjs'

const hotel=floor({catalog:Array.from({length:24},(_,id)=>({id,title:String(id)})),read:(_,d)=>d})
const screens=[
  {W:320,H:600,insets:{top:112,bottom:176}},
  {W:390,H:844,insets:{top:112,bottom:180}},
  {W:568,H:320,insets:{top:70,bottom:60,side:174}},
  {W:844,H:390,insets:{top:70,bottom:60,side:196}},
  {W:1240,H:780,insets:{top:112,bottom:58}}
]
const frame=(p,screen,previous,options={})=>
  cameraFrame(previous,p,hotel,{dt:1/60,dpr:2,...screen,...options})
const project=(c,p,dpr=2)=>({x:(p.x*c.scale+c.dx)/dpr,y:(p.y*c.scale+c.dy)/dpr})
const close=(a,b,delta=.001)=>assert.ok(Math.abs(a-b)<=delta,a+' differs from '+b)

test('phone arrival shows the desk, both walking lanes and room to step south',()=>{
  for(const screen of screens.slice(0,2)){
    const c=frame(spawn,screen)
    for(const x of [-790,-310]){
      const p=project(c,{x,y:2840})
      assert.ok(p.x>5&&p.x<screen.W-5)
      assert.ok(p.y>screen.insets.top+54)
    }
    assert.ok(project(c,{...spawn,y:3050}).y<screen.H-screen.insets.bottom)
    assert.ok(project(c,spawn).y<screen.H/2)
  }
})

test('silhouette and jump stay in the usable area across doors, walls, zoom and rotation',()=>{
  let previous
  for(const screen of screens)for(const zoom of [.8,1,1.25]){
    for(const [x,y] of [[-1440,5316],[3052,5316],[-1430,242],[3020,260],
      [-85,1310],[-69,1310],[0,780],[0,215],[-520,-500],[0,0]]){
      const p={x,y,jump:58}
      const c=frame(p,screen,previous,{zoom})
      const pos=project(c,p)
      const {W,H,insets:{top,bottom,side=0}}=screen
      assert.ok(pos.x-22*c.zoom>side&&pos.x+22*c.zoom<W-side)
      assert.ok(pos.y-116*c.zoom>=top-1&&pos.y+8*c.zoom<H-bottom)
      // Pointer to world must invert the rounded Canvas transform, even at a wall.
      close(c.x+(pos.x-W/2)/c.zoom,x)
      close(c.y+(pos.y-H/2)/c.zoom,y)
      previous=c
    }
  }
})

test('doorway pans between the two room edges without a one-frame cut or vertical shake',()=>{
  const screen=screens[4],left={x:-73,y:1310},right={x:-71,y:1310}
  const a=frame(left,screen)
  let c=a
  for(let i=0;i<80;i++){
    const next=frame(right,screen,c)
    assert.ok(next.x>=c.x)
    assert.ok(next.x-c.x<screen.W/next.zoom*.04)
    close(next.y,a.y)
    c=next
  }
  assert.ok(project(a,left).x>screen.W*.8)
  assert.ok(project(c,right).x<screen.W*.2)
  const reduced=frame(right,screen,c,{reduced:true})
  close(project(reduced,right).x,screen.W/2,.26)
})

test('camera follows the seat and tube instead of the old walking position',()=>{
  const screen=screens[1],chair=hotel.objects.find(o=>o.kind==='chair'&&o.y>4000)
  const standing=frame(spawn,screen)
  const seated=frame(spawn,screen,standing,{focus:chair})
  close(project(seated,chair).x,screen.W/2,.26)
  const far={x:1088*2147483647,y:-896*2147483647}
  const flight=frame(far,screen,seated,{riding:true})
  close(project(flight,far).x,screen.W/2,.26)
  const arrival=frame(spawn,screen,flight)
  close(arrival.x,standing.x)
  close(arrival.y,standing.y)
  const jumped=frame({...spawn,jump:58},screen,arrival)
  assert.deepEqual(project(jumped,spawn),project(arrival,spawn))
})

test('measure both thumb zones once and reserve their center corridor in either handedness',()=>{
  for(const left of [true,false]){
    let reads=0
    const rects={
      '#hud':{height:44,bottom:60},
      footer:{height:124,top:242},
      [left?'#stick':'#commands']:{height:124,left:20,right:174},
      [left?'#commands':'#stick']:{height:110,left:700,right:824},
      '#hint':{height:40,top:330,bottom:370},
    }
    const read=watchInsets({querySelector:key=>rects[key]?{getBoundingClientRect(){reads++;return rects[key]}}:null})
    const first=read(844,390)
    assert.equal(first.side,182)
    assert.equal(first.bottom,64)
    assert.equal(first.top,68)
    const count=reads
    assert.equal(read(844,390),first)
    assert.equal(reads,count)
    read(390,844)
    assert.ok(reads>count)
  }
})

test('notice oracle • wrapped, short and empty hints keep the same portrait projection',()=>{
  for(const W of [320,390,480])for(const safe of [0,32]){
    const top=75+safe
    const projectHint=height=>{
      const hint={getBoundingClientRect:()=>({height,top,bottom:top+height})}
      const doc={querySelector:s=>s==='#hint'?hint:null,defaultView:{getComputedStyle:()=>({
        top:top+'px',lineHeight:'19.6px',paddingTop:'7px',paddingBottom:'7px'
      })}}
      const insets=watchInsets(doc)(W,844)
      assert.ok(insets.top>=top+53)
      return frame(spawn,{W,H:844,insets},null,{zoom:.8}).dy
    }
    assert.equal(projectHint(53.2),projectHint(33.6))
    assert.equal(projectHint(53.2),projectHint(0))
  }
})
