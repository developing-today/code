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
  for(const screen of screens)for(const zoom of [.8,1,1.25]){
    let previous,prevP
    for(const [x,y] of [[-1440,5316],[3052,5316],[-1430,242],[3020,260],
      [-85,1310],[-69,1310],[0,780],[0,215],[-520,-500],[0,0]]){
      const p={x,y,jump:58}
      // Treat large teleports between non-adjacent test probes as fresh frames.
      if(prevP&&Math.hypot(x-prevP.x,y-prevP.y)>240)previous=undefined
      const c=frame(p,screen,previous,{zoom})
      const pos=project(c,p)
      const {W,H,insets:{top,bottom,side=0}}=screen
      const b=y>=220?hotel.bounds(x,y):null
      const tol=1/c.scale+.05
      const xPinned=b&&(c.x-c.w/2<=b.left+tol||c.x+c.w/2>=b.right-tol)
      const yPinned=b&&(c.y-c.h/2<=b.top+tol||c.y+c.h/2>=b.bottom-tol)
      if(!xPinned)assert.ok(pos.x-22*c.zoom>side&&pos.x+22*c.zoom<W-side)
      else assert.ok(pos.x>=-.5&&pos.x<=W+.5)
      if(!yPinned)assert.ok(pos.y-116*c.zoom>=top-1&&pos.y+8*c.zoom<H-bottom)
      else assert.ok(pos.y>=-.5&&pos.y<=H+.5)
      // Pointer to world must invert the rounded Canvas transform, even at a wall.
      close(c.x+(pos.x-W/2)/c.zoom,x)
      close(c.y+(pos.y-H/2)/c.zoom,y)
      previous=c
      prevP=p
    }
  }
})

test('oracle: hard room/exterior clamping prevents Warehouse, Atrium, and void bleed across all walls and screens',()=>{
  const probes=[
    // Hall north/east/south (note: [1400,240] is inside open NE Den)
    [1400,240],[3052,3000],[1400,5316],
    // Den north/west/east/south (including open NE corner)
    [2200,240],[860,800],[3052,800],[2200,1280],
    // Arcade north/west/south/east
    [-700,240],[-1440,1000],[-700,1820],[-92,1000],
    // Backroom south/east/west/north & service corridor north
    [400,1820],[820,1200],[-52,1200],[400,800],[0,240],
    // Reception west, Bar west/south
    [-1440,3000],[-1440,4500],[-500,5316],
  ]
  const den=hotel.bounds(2200,800)
  assert.deepEqual(den,{name:'Den',left:840,top:220,right:3072,bottom:1300})
  assert.deepEqual(hotel.bounds(1400,240),den)
  for(const screen of screens)for(const zoom of [.8,1,1.25]){
    for(const [x,y] of probes){
      const bounds=hotel.bounds(x,y)
      const p={x,y,jump:58}
      const c=frame(p,screen,null,{zoom})
      const b=bounds.name==='Arcade'||bounds.name==='Den'
        ?{...bounds,bottom:5336}
        :bounds.name==='Reception'&&screen.insets.top>0
          ?{...bounds,top:Math.max(1840,Math.min(bounds.top,bounds.top-screen.insets.top/c.zoom))}
          :bounds
      if(c.w<=b.right-b.left){
        assert.ok(c.x-c.w/2>=b.left,`left bleed at (${x},${y}) W=${screen.W} z=${zoom}: ${c.x-c.w/2} < ${b.left}`)
        assert.ok(c.x+c.w/2<=b.right,`right bleed at (${x},${y}) W=${screen.W} z=${zoom}: ${c.x+c.w/2} > ${b.right}`)
      }else if(b.name==='Backroom'){
        assert.ok(c.x+c.w/2<=b.right,`Backroom east bleed at (${x},${y}) W=${screen.W} z=${zoom}: ${c.x+c.w/2} > ${b.right}`)
        close(c.x,b.right-c.w/2,1/c.scale+.05)
      }else{
        close(c.x,(b.left+b.right)/2,.5)
      }
      if(c.h<=b.bottom-b.top){
        assert.ok(c.y-c.h/2>=b.top,`top bleed at (${x},${y}) H=${screen.H} z=${zoom}: ${c.y-c.h/2} < ${b.top}`)
        assert.ok(c.y+c.h/2<=b.bottom,`bottom bleed at (${x},${y}) H=${screen.H} z=${zoom}: ${c.y+c.h/2} > ${b.bottom}`)
      }else{
        close(c.y,(b.top+b.bottom)/2,.5)
      }
      // A subsequent jump frame from inside the room must not drift past walls.
      const next=frame({x,y,jump:58},screen,c,{zoom})
      if(next.w<=b.right-b.left){
        assert.ok(next.x-next.w/2>=b.left)
        assert.ok(next.x+next.w/2<=b.right)
      }else if(b.name==='Backroom'){
        assert.ok(next.x+next.w/2<=b.right)
        close(next.x,b.right-next.w/2,1/next.scale+.05)
      }
      if(next.h<=b.bottom-b.top){
        assert.ok(next.y-next.h/2>=b.top)
        assert.ok(next.y+next.h/2<=b.bottom)
      }
    }
  }
  // Viewport wider/taller than Backroom pins its east wall (S11.10); closed Den stays clamped/centered.
  const huge={W:2400,H:1800,insets:{top:112,bottom:58}}
  const br=hotel.bounds(400,1200)
  const brCam=frame({x:100,y:1800},huge,null,{zoom:.8})
  close(brCam.cx,br.right-brCam.w/2,.01)
  assert.ok(brCam.x+brCam.w/2<=br.right)
  close(brCam.x+brCam.w/2,br.right,1/brCam.scale+.05)
  close(brCam.cy,(br.top+br.bottom)/2,.01)
  const closedDenHotel=floor({catalog:[],read:(k,d)=>k==='den'?true:d})
  const ultraDen={W:3200,H:1440,insets:{top:112,bottom:58}}
  const denCam=cameraFrame(null,{x:2000,y:300},closedDenHotel,{dt:1/60,dpr:2,...ultraDen,zoom:.8})
  assert.ok(denCam.w>den.right-den.left)
  close(denCam.cx,(den.left+den.right)/2,.01)
  close(denCam.cy,(den.top+den.bottom)/2,.01)
})

test('Arcade aisle oracle • crossing either way tracks walking speed with no room pan',()=>{
  for(const screen of screens)for(const zoom of [.8,1,1.25]){
    for(const x of [-1150,-764,-370])for(const dir of [-1,1]){
      let prev=frame({x,y:1840-dir*30},screen,null,{zoom})
      for(let i=-29;i<=30;i++){
        const next=frame({x,y:1840+dir*i},screen,prev,{zoom})
        assert.ok(Math.abs(next.cy-prev.cy)<=1.01,'unexpected vertical pan')
        assert.ok(Math.abs(next.cx-prev.cx)<=1.01,'unexpected lateral pan')
        prev=next
      }
    }
  }
})

test('Open Den crossing oracle • walking across y=1300 with retracted gate has no vertical jump and smooth lateral ease near west wall',()=>{
  for(const screen of screens)for(const zoom of [.8,1,1.25]){
    for(const x of [1100,1956,2800])for(const dir of [-1,1]){
      let prev=frame({x,y:1300-dir*30},screen,null,{zoom})
      for(let i=-29;i<=30;i++){
        const next=frame({x,y:1300+dir*i},screen,prev,{zoom})
        assert.ok(Math.abs(next.cy-prev.cy)<=1.01,'unexpected vertical pan across open Den threshold')
        if(x>=1956)assert.ok(Math.abs(next.cx-prev.cx)<=1.01,'unexpected lateral pan away from west wall')
        else assert.ok(Math.abs(next.cx-prev.cx)<next.w*.05,'lateral ease too abrupt across open Den threshold')
        prev=next
      }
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
  const far={x:2176*2147483647,y:-1792*2147483647}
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

test('S11.10 oracle • live cameraFrame pins Backroom east wall on wide viewports across reduced motion, ultra-wide and unnamed bounds',()=>{
  const br=hotel.bounds(100,1310)
  assert.equal(br.name,'Backroom')
  const wide={W:1920,H:1080,insets:{top:112,bottom:58}}
  const c=frame({x:100,y:1310},wide,null,{zoom:1})
  assert.ok(c.w>br.right-br.left,`expected wide viewport w=${c.w} > ${br.right-br.left}`)
  close(c.cx,br.right-c.w/2,.001)
  assert.ok(c.x+c.w/2<=br.right)
  close(c.x+c.w/2,br.right,1/c.scale+.05)
  assert.ok(c.x-c.w/2<br.left,'left side must expose Arcade/thin wall beyond Backroom west wall')

  // Reduced motion still pins the Backroom east wall on wide viewports (matches computeCamera).
  const reduced=frame({x:100,y:1310},wide,null,{reduced:true})
  close(reduced.cx,br.right-reduced.w/2,.001)
  assert.ok(reduced.x+reduced.w/2<=br.right)
  close(reduced.x+reduced.w/2,br.right,1/reduced.scale+.05)

  // Maintenance passage (y < 780) shares Backroom east wall pinning.
  const passage=frame({x:0,y:400},wide,null)
  close(passage.cx,br.right-passage.w/2,.001)
  assert.ok(passage.x+passage.w/2<=br.right)

  // Ultra-wide viewport where br.right - w < exterior.left (-1460) stays pinned flush to east wall.
  const ultra={W:3200,H:1440,insets:{top:112,bottom:58}}
  const u1=frame({x:100,y:1310},ultra,null,{zoom:.8})
  assert.ok(br.right-u1.w<-1460)
  close(u1.cx,br.right-u1.w/2,.001)
  const u2=frame({x:120,y:1310},ultra,u1,{zoom:.8})
  close(u2.cx,br.right-u2.w/2,.001)
  assert.ok(u2.x+u2.w/2<=br.right)
  close(u2.x+u2.w/2,br.right,1/u2.scale+.05)

  // Unnamed bounds matching [-72, 840] (as passed in art.test.mjs) also pin east wall.
  const unnamedHotel={bounds:()=>({left:-72,right:840,top:780,bottom:1840})}
  const uNamed=cameraFrame(null,{x:100,y:1310},unnamedHotel,{dt:1/60,dpr:2,...wide,reduced:true})
  close(uNamed.cx,840-uNamed.w/2,.001)
  assert.ok(uNamed.x+uNamed.w/2<=840)

  // Warehouse (y < 220) and riding bypass pinning.
  const wh=frame({x:0,y:150},wide,null)
  close(wh.cx,0,.001)
  const ride=frame({x:100,y:1310},wide,null,{riding:true})
  close(ride.cx,100,.001)

  // Non-Backroom wide room stays centered.
  const den=hotel.bounds(2200,800)
  const denWide=frame({x:2000,y:800},ultra,null,{zoom:.8})
  assert.ok(denWide.w>den.right-den.left)
  close(denWide.cx,(den.left+den.right)/2,.01)
})

test('S11.10 oracle • wide doorway transitions smooth-pan from both Arcade and Hall to east-wall pin',()=>{
  const wide={W:1920,H:1080,insets:{top:112,bottom:58}}
  const br=hotel.bounds(100,1310)

  // Arcade -> Backroom smooth-pans east without a one-frame cut; avatar & thin wall end on the left.
  const arcadePos={x:-73,y:1310},backroomPos={x:-71,y:1310}
  const fromArcade=frame(arcadePos,wide)
  assert.ok(fromArcade.x+fromArcade.w/2<=-72)
  let c=fromArcade
  for(let i=0;i<160;i++){
    const next=frame(backroomPos,wide,c)
    assert.ok(next.x>=c.x,`unexpected westward step at frame ${i}: ${next.x} < ${c.x}`)
    assert.ok(next.x-c.x<next.w*.05,`cut too large at frame ${i}: ${next.x-c.x}`)
    assert.ok(next.x+next.w/2<=br.right+1/next.scale)
    c=next
  }
  close(c.cx,br.right-c.w/2,1)
  assert.ok(c.x+c.w/2<=br.right)
  const expectedAvatarX=wide.W-(br.right-backroomPos.x)*c.zoom
  close(project(c,backroomPos).x,expectedAvatarX,2)
  assert.ok(project(c,backroomPos).x<wide.W*.3,'avatar and thin wall must sit on the far (left) side')

  // Hall -> Backroom smooth-pans west without premature east-wall snap until reaching the target.
  const fromHall=frame({x:841,y:1310},wide)
  assert.ok(fromHall.cx>br.right-fromHall.w/2+10)
  const firstHallStep=frame({x:839,y:1310},wide,fromHall)
  assert.ok(firstHallStep.cx>br.right-firstHallStep.w/2+10,'must not snap on first frame from Hall')
  let h=firstHallStep
  for(let i=0;i<160;i++){
    const next=frame({x:839,y:1310},wide,h)
    assert.ok(next.x<=h.x,`unexpected eastward step at frame ${i}: ${next.x} > ${h.x}`)
    h=next
  }
  close(h.cx,br.right-h.w/2,1)
  assert.ok(h.x+h.w/2<=br.right)
})

test('S11.10 oracle • narrow viewport Backroom clamping and exact width threshold (w == 912)',()=>{
  const br=hotel.bounds(400,1200)
  const roomW=br.right-br.left
  assert.equal(roomW,912)

  // Narrow viewport (1240x780 @ zoom 1 -> w ~ 898 < 912) clamps cleanly to both walls.
  const narrow=screens[4]
  const west=frame({x:-50,y:1310},narrow,null,{zoom:1})
  assert.ok(west.w<roomW)
  assert.ok(west.x-west.w/2>=br.left)
  close(west.x-west.w/2,br.left,1/west.scale+.05)
  const east=frame({x:820,y:1310},narrow,null,{zoom:1})
  assert.ok(east.x+east.w/2<=br.right)
  close(east.x+east.w/2,br.right,1/east.scale+.05)
  const mid=frame({x:384,y:1310},narrow,null,{zoom:1})
  assert.ok(mid.x-mid.w/2>br.left&&mid.x+mid.w/2<br.right)
  close(mid.cx,384,.01)

  // Reduced motion on narrow Backroom preserves player centering (matches doorway test).
  const narrowReduced=frame({x:-71,y:1310},narrow,null,{zoom:1,reduced:true})
  close(project(narrowReduced,{x:-71,y:1310}).x,narrow.W/2,.26)

  // Exact boundary w === 912 uses normal clamping (both walls flush at center 384).
  // For W=912, H=700, zoom=1: z=min(912/510, clamp(min(912/740, 700/565), .92, 1.56))=1.2324 -> w=740.
  // Pick zoom so w is exactly 912 using synthetic hotel + cameraFrame zoom ratio.
  const exactHotel={bounds:()=>({name:'Backroom',left:-72,right:840,top:780,bottom:1840})}
  const base=cameraFrame(null,{x:100,y:1310},exactHotel,{W:912,H:700,dpr:2,zoom:1,insets:{top:112,bottom:58}})
  const exactZoom=1/base.zoom
  assert.ok(exactZoom>=.8&&exactZoom<=1.25,`exactZoom=${exactZoom}`)
  const atBoundary=cameraFrame(null,{x:100,y:1310},exactHotel,{W:912,H:700,dpr:2,zoom:exactZoom,insets:{top:112,bottom:58}})
  close(atBoundary.w,912,.001)
  close(atBoundary.cx,384,.001)
  assert.ok(atBoundary.x-atBoundary.w/2>=br.left)
  assert.ok(atBoundary.x+atBoundary.w/2<=br.right)

  // Just above threshold (W=913 at same z=1 -> w=913 > 912) pins east wall flush to 840.
  const justWide=cameraFrame(null,{x:100,y:1310},exactHotel,{W:913,H:700,dpr:2,zoom:exactZoom,insets:{top:112,bottom:58}})
  assert.ok(justWide.w>912)
  close(justWide.cx,840-justWide.w/2,.001)
  assert.ok(justWide.x+justWide.w/2<=840)
})

test('PBT oracle • random interior positions across all 7 rooms keep clamped camera strictly inside room bounds when viewport fits',()=>{
  const enclosed=floor({catalog:[],read:(k,d)=>k==='arcade'||k==='den'?true:d})
  const rooms=[
    {name:'Arcade',left:-1460,top:220,right:-72,bottom:1840},
    {name:'Backroom',left:-72,top:780,right:840,bottom:1840},
    {name:'Atrium',left:-1460,top:1840,right:840,bottom:2640},
    {name:'Reception',left:-1460,top:2640,right:840,bottom:3792},
    {name:'Bar',left:-1460,top:3792,right:840,bottom:5336},
    {name:'Den',left:840,top:220,right:3072,bottom:1300},
    {name:'Hall',left:840,top:1300,right:3072,bottom:5336},
  ]
  // Deterministic LCG so failures reproduce identically.
  let seed=0x9e3779b9
  const rand=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed/0x100000000}
  const between=(lo,hi)=>lo+rand()*(hi-lo)

  for(const rm of rooms){
    for(const screen of screens){
      for(const zoom of [.8,1,1.25]){
        for(let i=0;i<16;i++){
          const x=between(rm.left+20,rm.right-20)
          const y=between(rm.top+20,rm.bottom-20)
          const c=cameraFrame(null,{x,y,jump:0},enclosed,{dt:1/60,dpr:2,...screen,zoom})
          const b=enclosed.bounds(x,y)
          assert.equal(b.name,rm.name,`expected point (${x.toFixed(1)},${y.toFixed(1)}) inside ${rm.name}, got ${b.name}`)
          const roomW=b.right-b.left
          if(c.w<=roomW){
            assert.ok(c.x-c.w/2>=b.left,`${b.name} left bleed (${c.x-c.w/2} < ${b.left}) at (${x.toFixed(1)},${y.toFixed(1)}) W=${screen.W} z=${zoom}`)
            assert.ok(c.x+c.w/2<=b.right,`${b.name} right bleed (${c.x+c.w/2} > ${b.right}) at (${x.toFixed(1)},${y.toFixed(1)}) W=${screen.W} z=${zoom}`)
          }
          // Reception extends north only up to top HUD band inside open Atrium (y>=1840), never exterior void.
          const effTop=b.name==='Reception'&&screen.insets.top>0?Math.max(1840,Math.min(b.top,b.top-screen.insets.top/c.zoom)):b.top
          const effH=b.bottom-effTop
          if(c.h<=effH){
            assert.ok(c.y-c.h/2>=effTop,`${b.name} top bleed (${c.y-c.h/2} < ${effTop}) at (${x.toFixed(1)},${y.toFixed(1)}) H=${screen.H} z=${zoom}`)
            assert.ok(c.y+c.h/2<=b.bottom,`${b.name} bottom bleed (${c.y+c.h/2} > ${b.bottom}) at (${x.toFixed(1)},${y.toFixed(1)}) H=${screen.H} z=${zoom}`)
          }
        }
      }
    }
  }
  // Regression oracles for screenshots 09_071135.jpg (Hall west void) and 10_071747.jpg (Arcade north Warehouse bleed).
  for(const screen of screens){
    const hallEdge=cameraFrame(null,{x:860,y:1500},enclosed,{dt:1/60,dpr:2,...screen,zoom:1})
    assert.ok(hallEdge.x-hallEdge.w/2>=840,`Hall west wall void bleed on ${screen.W}x${screen.H}`)
    const arcadeNorth=cameraFrame(null,{x:-700,y:240},enclosed,{dt:1/60,dpr:2,...screen,zoom:1})
    assert.ok(arcadeNorth.y-arcadeNorth.h/2>=220,`Arcade north Warehouse bleed on ${screen.W}x${screen.H}`)
    const arcadeClosedSouth=cameraFrame(null,{x:-700,y:1820},enclosed,{dt:1/60,dpr:2,...screen,zoom:1})
    assert.ok(arcadeClosedSouth.y+arcadeClosedSouth.h/2<=1840,`Arcade closed south Atrium bleed on ${screen.W}x${screen.H}`)
  }
  // With Reception insets.top=0, Reception north edge also clamps strictly at y=2640.
  const recStrict=cameraFrame(null,{x:-550,y:2660},enclosed,{dt:1/60,dpr:2,W:1240,H:780,insets:{top:0,bottom:0},zoom:1})
  assert.ok(recStrict.y-recStrict.h/2>=2640,`Reception strict top clamp violated: ${recStrict.y-recStrict.h/2}`)
})

test('Backroom exterior wall clamp oracle • Arcade camera stops at x=-72 along the shrouded Backroom partition',()=>{
  const openArcade=floor({catalog:[],read:(_k,d)=>d})
  const c=cameraFrame(null,{x:-90,y:1800},openArcade,{dt:1/60,dpr:2,W:1024,H:720,insets:{top:0,bottom:0},zoom:1})
  assert.ok(c.x+c.w/2<=-72,`Arcade camera bled past Backroom wall x=-72: ${c.x+c.w/2}`)
})

