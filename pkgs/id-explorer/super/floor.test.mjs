import test from 'node:test'
import assert from 'node:assert/strict'
import {tableStart,move} from './backroom.mjs'
import {floor,spawn,pitches} from './floor.mjs'

const catalog=Array.from({length:30},(_,id)=>({id,title:'Slot '+id}))
const model=(state={})=>floor({catalog,read:(key,defaultValue)=>state[key]??defaultValue})
const {objects,room,bounds}=model()
const all=kind=>objects.filter(o=>o.kind===kind)

test('Oracle • floor drawing, first room, unobstructed east sight line, three pitches and two banks then three banks',()=>{
  assert.equal(room(spawn.x,spawn.y),'Reception')
  assert.equal(room(-710,2220),'Atrium')
  assert.equal(room(-710,1500),'Arcade')
  assert.equal(room(-64,1310),'Backroom')
  assert.equal(room(0,218),'Warehouse')
  assert.equal(bounds(-100,1310).right,bounds(0,1310).left)
  const pool=all('pool')[0]
  assert.ok(pool.x>0)
  assert.ok(all('chess')[0].y>pool.y)
  assert.ok(all('crt')[0].y<pool.y)
  assert.ok(all('fridge')[0].x<all('sink')[0].x)
  assert.ok(all('fridge')[0].y>pool.y)
  const clear=(x,y)=>objects.every(o=>!o.solid || Math.abs(o.x-x)>=o.w/2+11 || Math.abs(o.y-y)>=o.h/2+11)
  for(let x=-330;x<440;x++)assert.ok(clear(x,1310))
  for(let y=220;y<=1310;y++)assert.ok(clear(0,y))
  for(let y=1740;y<=2600;y++)assert.ok(clear(-710,y))
  assert.ok(!clear(-710,2640),'Reception-to-Atrium wall at y=2640 must be solid')
  for(let y=2400;y<=2900;y++)assert.ok(clear(900,y))
  assert.equal(all('net').length,pitches.length*2)
  assert.equal(all('gate').length,6)
  const cabinets=all('cabinet')
  assert.deepEqual(cabinets.map(o=>o.game.id),catalog.slice(0,24).map(g=>g.id))
  const rows=[...new Set(cabinets.map(o=>o.y))].sort((a,b)=>b-a)
  assert.deepEqual(rows.map(y=>cabinets.filter(o=>o.y===y).length),[6,6,6,6])
  for(const a of cabinets)for(const b of cabinets)if(a!==b) {
    assert.ok(Math.abs(a.x-b.x)>=a.w+44 || Math.abs(a.y-b.y)>=a.h+66)
  }
})

test('Oracle • rail override beats gate setting and shutter follows current shared state',()=>{
  const state={}
  const {objects}=model(state)
  for(const o of objects.filter(o=>o.kind==='gate'||o.kind==='shutter')) {
    const start=o.kind==='gate'
    assert.equal(o.solid,start)
    state[o.key]=!start
    assert.equal(o.solid,!start)
    state[o.key]=start
    if(start) {
      state[o.gateKey]=false
      assert.equal(o.solid,false)
      delete state[o.gateKey]
    }
  }
})

test('Oracle • flood fill for a 22 px body connects reception to all fixtures, to the threshold and never into locked rooms',()=>{
  // Rasterize Minkowski-expanded obstacles. Cardinal moves of ten pixels cannot skip a solid.
  const cols=460,rows=520,grid=new Uint8Array(cols*rows)
  const idx=(x,y)=>(x+1480)/10+cols*((y-200)/10)
  const visit=(x,y,w,h,r,fn)=>{
    for(let u=Math.ceil((x-w/2-r)/10)*10;u<=x+w/2+r;u+=10)
      for(let v=Math.ceil((y-h/2-r)/10)*10;v<=y+h/2+r;v+=10){
        if(u>=-1460 && u<=3072 && v>=220 && v<=5336)fn(idx(u,v))
      }
  }
  for(const o of objects)if(o.solid)visit(o.x,o.y,o.w,o.h,11,i=>grid[i]=1)
  const queue=[idx(spawn.x,spawn.y)]
  assert.equal(grid[queue[0]],0)
  grid[queue[0]]=2
  for(let head=0;head<queue.length;head++){
    const i=queue[head]
    for(const j of [i+1,i-1,i+cols,i-cols]){
      if(j<2*cols || grid[j]!==0)continue
      grid[j]=2
      queue.push(j)
    }
  }
  assert.equal(grid[idx(0,220)],2)
  assert.equal(grid[idx(2900,370)],2)
  assert.equal(grid[idx(470,620)],0)
  for(const o of objects.filter(o=>o.label)){
    let reached=false
    visit(o.x,o.y,o.w,o.h,38,i=>{if(grid[i]===2)reached=true})
    assert.ok(reached,o.kind+' near '+o.x+','+o.y)
  }
})

test('Oracle • dynamic Arcade aisle widths derived from floor().objects accommodate multi-user clearance',()=>{
  const cabs=all('cabinet')
  const walls=all('wall').filter(w=>w.solid)
  assert.ok(cabs.length>0,'expected arcade cabinets')
  const boxOf=o=>({left:o.x-o.w/2,right:o.x+o.w/2,top:o.y-o.h/2,bottom:o.y+o.h/2})
  const cabsMinX=Math.min(...cabs.map(c=>c.x-c.w/2))
  const cabsMaxX=Math.max(...cabs.map(c=>c.x+c.w/2))
  const cabsMinY=Math.min(...cabs.map(c=>c.y-c.h/2))
  const cabsMaxY=Math.max(...cabs.map(c=>c.y+c.h/2))
  const overlaps=(aMin,aMax,bMin,bMax)=>aMax>bMin&&aMin<bMax
  const westWalls=walls.map(boxOf).filter(b=>b.bottom-b.top>b.right-b.left&&overlaps(b.top,b.bottom,cabsMinY,cabsMaxY)&&b.right<=cabsMinX)
  const eastWalls=walls.map(boxOf).filter(b=>b.bottom-b.top>b.right-b.left&&overlaps(b.top,b.bottom,cabsMinY,cabsMaxY)&&b.left>=cabsMaxX)
  const northWalls=walls.map(boxOf).filter(b=>b.right-b.left>b.bottom-b.top&&overlaps(b.left,b.right,cabsMinX,cabsMaxX)&&b.bottom<=cabsMinY)
  const southWalls=walls.map(boxOf).filter(b=>b.right-b.left>b.bottom-b.top&&overlaps(b.left,b.right,cabsMinX,cabsMaxX)&&b.top>=cabsMaxY)
  assert.ok(westWalls.length>0,'expected west enclosure wall')
  assert.ok(eastWalls.length>0,'expected east enclosure wall')
  assert.ok(northWalls.length>0,'expected north enclosure wall')
  assert.ok(southWalls.length>0,'expected south enclosure wall')
  const westEdge=Math.max(...westWalls.map(b=>b.right))
  const eastEdge=Math.min(...eastWalls.map(b=>b.left))
  const northEdge=Math.max(...northWalls.map(b=>b.bottom))
  const southEdge=Math.min(...southWalls.map(b=>b.top))
  assert.ok([westEdge,eastEdge,northEdge,southEdge].every(Number.isFinite))
  const interiorWalls=walls.map(boxOf).filter(b=>b.left<eastEdge&&b.right>westEdge&&b.top<southEdge&&b.bottom>northEdge)
  assert.equal(interiorWalls.length,0,'expected no interior wall blocking Arcade aisles/zone: '+JSON.stringify(interiorWalls))
  // Cluster cabinets by Y row and verify every horizontal gap and enclosure edge clearance directly.
  const rowYs=[...new Set(cabs.map(c=>c.y))].sort((a,b)=>a-b)
  assert.equal(rowYs.length,4)
  const rowBands=[]
  for(const y of rowYs){
    const row=cabs.filter(c=>c.y===y).sort((a,b)=>a.x-b.x)
    const rowHeight=Math.max(...row.map(c=>c.h))
    rowBands.push({y,top:y-rowHeight/2,bottom:y+rowHeight/2})
    assert.ok(row[0].x-row[0].w/2-westEdge>=44,'west wall clearance')
    assert.ok(eastEdge-(row.at(-1).x+row.at(-1).w/2)>=44,'east wall clearance')
    for(let i=1;i<row.length;i++){
      const gapX=(row[i].x-row[i].w/2)-(row[i-1].x+row[i-1].w/2)
      assert.ok(gapX>=44,'side aisle/cabinet horizontal clearance >= 2-user width: '+gapX)
    }
  }
  assert.ok(rowBands[0].top-northEdge>=66,'north clearance')
  assert.ok(southEdge-rowBands.at(-1).bottom>=66,'south foyer clearance')
  for(let i=1;i<rowBands.length;i++){
    const gapY=rowBands[i].top-rowBands[i-1].bottom
    assert.ok(gapY>=66,'back-to-back/cross aisle >= 3-user clearance: '+gapY)
  }
})

test('Oracle • Backroom fridge sits on South wall immediately west of sink with grounded outlet/cord clear of open door, chair & SW corner (#28237)',()=>{
  const fridge=all('fridge')[0]
  const sink=all('sink')[0]
  const southWall=all('wall').filter(w=>w.w>w.h&&w.y>fridge.y&&w.x-w.w/2<fridge.x&&w.x+w.w/2>fridge.x).sort((a,b)=>a.y-b.y)[0]
  assert.ok(southWall,'expected South wall behind fridge')
  const southWallInner=southWall.y-southWall.h/2
  const southWallRim=southWallInner-54-2
  const fridgeLeft=fridge.x-fridge.w/2
  const fridgeRight=fridge.x+fridge.w/2
  const fridgeTop=fridge.y-fridge.h/2
  const fridgeBottom=fridge.y+fridge.h/2
  const sinkLeft=sink.x-sink.w/2
  const sinkBottom=sink.y+sink.h/2
  // Immediately west of sink, flush with sink south edge and clear of South wall inner face.
  assert.ok(fridgeRight<sinkLeft,'fridge must sit strictly west of sink')
  assert.ok(sinkLeft-fridgeRight<=10,'fridge must sit immediately west of sink')
  assert.equal(fridgeBottom,sinkBottom,'fridge south edge must align flush with sink/counter')
  assert.ok(fridgeBottom<southWallInner&&southWallInner-fridgeBottom<=5,'fridge must sit flush against South wall without overlapping it')
  // Zero overlap with any other solid wall, sink, or chair.
  for(const other of objects.filter(o=>o!==fridge&&o.solid&&['wall','sink','shelf','chair','pool','chess'].includes(o.kind))){
    const overlap=fridgeLeft<other.x+other.w/2&&fridgeRight>other.x-other.w/2&&fridgeTop<other.y+other.h/2&&fridgeBottom>other.y-other.h/2
    assert.equal(overlap,false,'fridge must not overlap '+other.kind+' at '+other.x+','+other.y)
  }
  const doorWorld={left:fridgeLeft-22,right:fridgeLeft,top:fridge.y-66,bottom:fridge.y+46}
  const paintFridge=open=>{
    const rects=[]
    const ctx=new Proxy({
      save(){},restore(){},
      fillRect(x,y,w,h){rects.push({x:fridge.x+x,y:fridge.y+y,w,h,fill:this.fillStyle})},
    },{get:(o,k)=>o[k]??(()=>{})})
    model({fridge:{open}}).paint(ctx,fridge)
    return rects
  }
  const rectOverlaps=(a,b)=>a.x<b.right&&a.x+a.w>b.left&&a.y<b.bottom&&a.y+a.h>b.top
  for(const open of [false,true]){
    const rects=paintFridge(open)
    const plates=rects.filter(r=>r.fill==='#fff0c4'&&r.w>=12&&r.h>=16&&r.x+r.w<doorWorld.left)
    assert.equal(plates.length,1,'expected ivory outlet faceplate on South wall immediately west of fridge & open door (open='+open+')')
    const plate=plates[0]
    assert.ok(plate.x+plate.w<doorWorld.left,'outlet faceplate must clear open door sweep')
    assert.ok(plate.y+plate.h<=southWallRim,'outlet faceplate must stay visible above South wall rim')
    assert.ok(southWallRim-(plate.y+plate.h)<=8,'outlet faceplate must be grounded at South wall rim, not floating mid-floor')
    const sockets=rects.filter(r=>r.fill==='#120f23'&&r.w===3&&r.h===5&&r.x>=plate.x&&r.x+r.w<=plate.x+plate.w&&r.y>=plate.y&&r.y+r.h<=plate.y+plate.h)
    assert.equal(sockets.length,2,'expected two socket slots inside outlet faceplate (open='+open+')')
    // Plugged cord must visibly connect outlet faceplate to fridge left edge above South wall rim.
    const cordRun=rects.find(r=>r.fill==='#120f23'&&r.w>=20&&r.h===3&&r.x>=plate.x&&r.x<=plate.x+plate.w)
    assert.ok(cordRun,'expected horizontal cord connecting outlet to fridge (open='+open+')')
    assert.equal(cordRun.x+cordRun.w,fridgeLeft,'cord must reach fridge left edge (open='+open+')')
    assert.ok(cordRun.y+cordRun.h<=southWallRim,'cord must stay visible above South wall rim (open='+open+')')
    assert.equal(rects.filter(r=>r.fill==='#fff0c4'&&r.x<fridgeLeft&&r.w>=12&&r.h>=16&&r.h<=30&&rectOverlaps(r,doorWorld)).length,0,'no ivory outlet plate behind open door sweep (open='+open+')')
    for(const ch of all('chair')){
      const cb={left:ch.x-ch.w/2,right:ch.x+ch.w/2,top:ch.y-ch.h/2,bottom:ch.y+ch.h/2}
      assert.equal(rectOverlaps(plate,cb),false,'outlet must clear chair at '+ch.x+','+ch.y)
      assert.equal(rectOverlaps(doorWorld,cb),false,'open fridge door must clear chair at '+ch.x+','+ch.y)
    }
  }
  // Entire unused SW Backroom corner (x=100..360, y=1480..1760) remains open walkable floor.
  for(let x=100;x<=360;x+=40)for(let y=1480;y<=1760;y+=40){
    assert.ok(objects.every(o=>!o.solid||Math.abs(o.x-x)>=o.w/2||Math.abs(o.y-y)>=o.h/2))
  }
  assert.equal(room(3072,5336),'Hall')
  assert.equal(room(3072,500),'Den')
  assert.equal(room(100,5336),'Bar')
  const emptyModel=floor({catalog:[],read:(_k,d)=>d})
  assert.equal(emptyModel.objects.filter(o=>o.kind==='cabinet').length,24)
  assert.ok(emptyModel.objects.filter(o=>o.kind==='cabinet').every(o=>Number.isFinite(o.slot)&&o.game===undefined))
  // Lowered vertical gate paints a lengthwise 3 x h stripe.
  const openModel=model({gate1w:false})
  const vGate=openModel.objects.find(o=>o.key==='gate1w')
  assert.equal(vGate.solid,false)
  const gRects=[]
  const gCtx=new Proxy({save(){},restore(){},fillRect(x,y,w,h){gRects.push({x,y,w,h})}},{get:(o,k)=>o[k]??(()=>{})})
  openModel.paint(gCtx,vGate)
  assert.ok(gRects.some(r=>r.w===3&&r.h===vGate.h))
})

test('Oracle • Backroom CRT layout has outlet on north wall, cord/plug left, trash LEFT of desk, and setPalette resets cleanly',()=>{
  const crt=all('crt')[0]
  const deskLeft=crt.x-crt.w/2
  const rects=[],ovals=[],polyPts=[]
  let inPoly=false
  const ctx=new Proxy({
    save(){},restore(){},
    fillRect(x,y,w,h){rects.push({lx:x,ly:y,x:crt.x+x,y:crt.y+y,w,h,fill:this.fillStyle})},
    ellipse(x,y,rx,ry){ovals.push({lx:x,ly:y,x:crt.x+x,y:crt.y+y,rx,ry,fill:this.fillStyle})},
    beginPath(){inPoly=true},
    moveTo(x,y){if(inPoly)polyPts.push({lx:x,ly:y,x:crt.x+x,y:crt.y+y})},
    lineTo(x,y){if(inPoly)polyPts.push({lx:x,ly:y,x:crt.x+x,y:crt.y+y})},
    closePath(){inPoly=false},
  },{get:(o,k)=>o[k]??(()=>{})})
  const hotel=model()
  hotel.paint(ctx,crt)
  // Outlet faceplate sits strictly LEFT of desk anchored onto the north Backroom wall face (y=716..790).
  const plate=rects.find(r=>r.fill==='#fff0c4'&&r.w>=12&&r.h>=20&&r.x+r.w<deskLeft)
  assert.ok(plate,'expected ivory outlet faceplate strictly west of CRT desk')
  assert.ok(plate.y>=716&&plate.y+plate.h<=790,'CRT outlet faceplate must sit on the actual north wall (y=716..790)')
  const slots=rects.filter(r=>r.fill==='#120f23'&&r.h>r.w&&r.x>=plate.x&&r.x+r.w<=plate.x+plate.w&&r.y>=plate.y&&r.y+r.h<=plate.y+plate.h)
  assert.equal(slots.length,4,'expected two stacked vertical grounded slot pairs')
  const distinctYs=[...new Set(slots.map(s=>s.y))].sort((a,b)=>a-b)
  assert.equal(distinctYs.length,2,'slot pairs must be vertically stacked on two rows')
  // Unplugged plug sits strictly LEFT of desk with vertical gap below outlet faceplate.
  const plug=rects.find(r=>r.fill==='#252237'&&r.x+r.w<deskLeft&&r.w>=8&&r.h>=8)
  assert.ok(plug,'expected dark unplugged plug on left side')
  assert.ok(plug.y>plate.y+plate.h+10,'unplugged plug must sit visibly separated below outlet faceplate')
  // Tapered steel wastebasket sits strictly LEFT of desk, clear of dangling plug/cord.
  const rim=ovals.find(o=>o.fill==='#3a3647'&&o.lx<0)
  assert.ok(rim,'expected wastebasket rim oval on left side of CRT desk')
  assert.ok(rim.x+rim.rx<deskLeft,'wastebasket must sit strictly west of CRT desk')
  assert.equal(polyPts.length,4,'expected 4-vertex tapered wastebasket cylinder')
  assert.ok(polyPts.every(pt=>pt.x<deskLeft),'all wastebasket vertices must sit left of CRT desk')
  const maxBasketX=Math.max(...polyPts.map(pt=>pt.x))
  assert.ok(maxBasketX<plug.x-4,'wastebasket must clear the dangling plug')
  const topWidth=Math.abs(polyPts[1].lx-polyPts[0].lx)
  const botWidth=Math.abs(polyPts[2].lx-polyPts[3].lx)
  assert.ok(topWidth>botWidth,'wastebasket must taper narrower toward base')

  // setPalette mutates in place (keeps objects ref) and resets cleanly back to base on {}.
  const refs=hotel.objects
  const frostRects=[]
  const fCtx=new Proxy({save(){},restore(){},fillRect(x,y,w,h){frostRects.push({fill:this.fillStyle})}},{get:(o,k)=>o[k]??(()=>{})})
  hotel.setPalette({ivory:'#eef8ff'})
  hotel.paint(fCtx,crt)
  assert.equal(hotel.objects,refs)
  assert.ok(frostRects.some(r=>r.fill==='#eef8ff'))
  const resetRects=[]
  const rCtx=new Proxy({save(){},restore(){},fillRect(x,y,w,h){resetRects.push({fill:this.fillStyle})}},{get:(o,k)=>o[k]??(()=>{})})
  hotel.setPalette({})
  hotel.paint(rCtx,crt)
  assert.ok(resetRects.some(r=>r.fill==='#fff0c4'))
  assert.ok(!resetRects.some(r=>r.fill==='#eef8ff'))

  // Custom non-base key must be deleted by setPalette({}) (kills M10).
  const chair={kind:'chair',tone:'customTestKey',x:0,y:0,w:46,h:38}
  const customFills=[]
  const cCtx=new Proxy({save(){},restore(){},fillRect(){customFills.push(this.fillStyle)}},{get:(o,k)=>o[k]??(()=>{})})
  hotel.setPalette({customTestKey:'#123456'})
  hotel.paint(cCtx,chair)
  assert.ok(customFills.includes('#123456'),'expected customTestKey to apply before reset')
  const clearedFills=[]
  const dCtx=new Proxy({save(){},restore(){},fillRect(){clearedFills.push(this.fillStyle)}},{get:(o,k)=>o[k]??(()=>{})})
  hotel.setPalette({})
  hotel.paint(dCtx,chair)
  assert.ok(!clearedFills.includes('#123456'),'setPalette({}) must delete custom non-base keys')

  // Undefined override values must not leak undefined into fillStyle (R5).
  const bar=all('bar')[0]
  const barFills=[]
  const bCtx=new Proxy({save(){},restore(){},fillRect(){barFills.push(this.fillStyle)}},{get:(o,k)=>o[k]??(()=>{})})
  hotel.setPalette({wood:undefined})
  hotel.paint(bCtx,bar)
  assert.ok(!barFills.includes(undefined),'setPalette({wood:undefined}) must not leak undefined fillStyle')
  assert.ok(barFills.includes('#783c3c'),'setPalette({wood:undefined}) must preserve base.wood')
})

test('oracle: fireplaces flush to solid walls, NW/NE wall molding trimmed, Reception wall closed, chess-pool spaced, chair facings rendered, and breakroom shutter separated',()=>{
  const walls=all('wall').filter(w=>w.solid)
  const fires=all('fire')
  assert.equal(fires.length,4)
  for(const f of fires){
    const fl=f.x-f.w/2,fr=f.x+f.w/2,ft=f.y-f.h/2,fb=f.y+f.h/2
    const touchesWall=walls.some(w=>{
      const wl=w.x-w.w/2,wr=w.x+w.w/2,wt=w.y-w.h/2,wb=w.y+w.h/2
      const overlapX=Math.min(fr,wr)-Math.max(fl,wl)
      const overlapY=Math.min(fb,wb)-Math.max(ft,wt)
      const touchesH=overlapX>0&&(Math.abs(ft-wb)<=1||Math.abs(fb-wt)<=1)
      const touchesV=overlapY>0&&(Math.abs(fl-wr)<=1||Math.abs(fr-wl)<=1)
      return touchesH||touchesV
    })
    assert.ok(touchesWall,`fireplace at (${f.x},${f.y}) must sit flush against a solid wall`)
  }
  // Exterior horizontal wall molding/wainscot must stop strictly inside vertical walls (-1450..3062).
  const nwWall=walls.find(w=>w.w>w.h&&w.y===220&&w.x-w.w/2===-1460)
  const neWall=walls.find(w=>w.w>w.h&&w.y===220&&w.x+w.w/2===3072)
  for(const [wallObj,checkEdge] of [[nwWall,'west'],[neWall,'east']]){
    assert.ok(wallObj)
    const rects=[]
    const ctx=new Proxy({save(){},restore(){},fillRect(x,y,w,h){rects.push({x:wallObj.x+x,y:wallObj.y+y,w,h,fill:this.fillStyle})}},{get:(o,k)=>o[k]??(()=>{})})
    model().paint(ctx,wallObj)
    const trims=rects.filter(r=>r.fill==='#c26b45'||r.fill==='#783c3c')
    assert.ok(trims.length>=2)
    if(checkEdge==='west')assert.ok(trims.every(r=>r.x>=-1450),'NW molding must not extend past west wall inner face')
    if(checkEdge==='east')assert.ok(trims.every(r=>r.x+r.w<=3062),'NE molding must not extend past east wall inner face')
  }
  // Reception-to-Atrium baffle at y=2640 spans -1460 to -72, leaving -72..840 open.
  const recWalls=walls.filter(w=>w.w>w.h&&w.y===2640)
  assert.equal(recWalls.length,1)
  assert.equal(recWalls[0].x-recWalls[0].w/2,-1460)
  assert.equal(recWalls[0].x+recWalls[0].w/2,-72)
  assert.ok(objects.every(o=>!o.solid||Math.abs(o.x-280)>=o.w/2+11||Math.abs(o.y-2640)>=o.h/2+11),'east of Reception baffle must be open')
  // Backroom north chess chair has ample walkway clearance south of the pool rail.
  const pool=all('pool')[0]
  const northChessChair=all('chair').filter(c=>c.activity==='chess').sort((a,b)=>a.y-b.y)[0]
  assert.ok(northChessChair.y-northChessChair.h/2-(pool.y+pool.h/2)>=100,'north chess chair must clear pool rail')
  // Every chair declares an explicit facing in n/s/e/w and renders backrest on opposite edge.
  const chairs=all('chair')
  const validFacings=new Set(['n','s','e','w'])
  assert.ok(chairs.every(c=>validFacings.has(c.facing)),'every chair must have explicit facing n/s/e/w')
  for(const f of ['n','s','e','w'])assert.ok(chairs.some(c=>c.facing===f),'expected chair facing '+f)
  const backrestRim='#fff0c4' // metal tone rim
  const paintChair=facing=>{
    const rects=[]
    const ctx=new Proxy({save(){},restore(){},fillRect(x,y,w,h){rects.push({x,y,w,h,fill:this.fillStyle})}},{get:(o,k)=>o[k]??(()=>{})})
    model().paint(ctx,{kind:'chair',tone:'metal',facing,x:0,y:0,w:46,h:38})
    return rects.find(r=>r.fill===backrestRim&&r.h===3)
  }
  const backN=paintChair('n'),backS=paintChair('s'),backE=paintChair('e'),backW=paintChair('w')
  assert.ok(backN.y>backS.y,'north-facing backrest sits on south edge')
  assert.ok(backE.x<backW.x,'east-facing backrest sits on west edge')
  assert.ok(backE.w<20&&backW.w<20&&backN.w>30&&backS.w>30,'e/w backrests are narrow vertical slabs, n/s are wide horizontal slabs')
  // Backroom-Arcade door uses independent 'breakroom' key from main 'arcade' shutter.
  const state={}
  const m=model(state)
  const brDoor=m.objects.find(o=>o.kind==='shutter'&&o.x===-72&&o.y===1310)
  const mainGate=m.objects.find(o=>o.kind==='shutter'&&o.x===-764&&o.y===1840)
  assert.equal(brDoor.key,'breakroom')
  assert.equal(mainGate.key,'arcade')
  state.breakroom=true
  assert.equal(brDoor.solid,true)
  assert.equal(mainGate.solid,false)
  state.breakroom=false
  state.arcade=true
  assert.equal(brDoor.solid,false)
  assert.equal(mainGate.solid,true)
})


test('Exterior Mask oracle • Backroom renders as seamless exterior #130e22 from Hotel with hideBackroom, backroomOnly flags, vertical locked door, and nondescript breakroom door',()=>{
  const rects=[],moves=[]
  const ctx={save(){},restore(){},beginPath(){},rect(){},clip(){},rotate(){},scale(){},
    ellipse(){},fill(){},translate(x,y){moves.push([x,y])},
    fillRect(x,y,w,h){rects.push({x,y,w,h,color:this.fillStyle})}}
  model().coverInterior(ctx,300,1840,1050,800,1)
  assert.ok(rects.some(r=>r.color==='#130e22'&&r.x===-62&&r.y===154&&r.w===892&&r.h===1676),'coverInterior must fill entire Backroom + north extrusion with exterior #130e22')
  assert.ok(!rects.some(r=>r.color==='#2a2349'),'coverInterior must never draw fake purple Arcade carpet tiles')
  assert.ok(!moves.some(([,y])=>y===1740),'coverInterior must never draw fake plants at y=1740')
  assert.deepEqual(moves.at(-1),[246,1840],'coverInterior must repaint raised Atrium north wall cleanly')

  const hiddenRects=[]
  const hCtx={save(){},restore(){},beginPath(){},rect(){},clip(){},rotate(){},scale(){},
    ellipse(){},fill(){},translate(){},
    fillRect(x,y,w,h){hiddenRects.push({x,y,w,h,color:this.fillStyle})}}
  model().draw(hCtx,300,1000,1050,800,{hideBackroom:true})
  assert.ok(!hiddenRects.some(r=>r.color==='#323341'||r.color==='#4e505e'),'hideBackroom must skip Backroom floor tiles')

  // Every Backroom fixture and Backroom-only wall is flagged backroomOnly.
  for(const kind of ['pool','chess','crt','fridge','sink','shelf']){
    assert.ok(all(kind).every(o=>o.backroomOnly===true),`${kind} must be flagged backroomOnly`)
  }
  const brSeats=all('chair').filter(o=>o.x>-72&&o.x<840&&o.y>220&&o.y<1840)
  assert.ok(brSeats.length===3&&brSeats.every(o=>o.backroomOnly===true),'only chess/CRT chairs should exist inside Backroom and all must be backroomOnly')
  const brWalls=all('wall').filter(w=>w.backroomOnly===true)
  assert.equal(brWalls.length,4,'expected corridor, ceiling, and both north Backroom wall segments tagged backroomOnly')

  // Diagram locked door sits vertically on x=840 at y=310 inside Hall/Backroom divider wall.
  const locked=all('locked')[0]
  assert.equal(locked.x,840)
  assert.equal(locked.y,310)
  assert.equal(locked.w,20)
  assert.equal(locked.h,72)
  const lockRects=[]
  const lCtx=new Proxy({save(){},restore(){},fillRect(x,y,w,h){lockRects.push({x:locked.x+x,y:locked.y+y,w,h,fill:this.fillStyle})}},{get:(o,k)=>o[k]??(()=>{})})
  model().paint(lCtx,locked)
  assert.ok(lockRects.some(r=>r.fill==='#f8cf65'&&r.w===5&&r.h===9),'vertical locked door must render gold handle')

  // Closed breakroom door paints no glowing chevrons outside [-84, -60].
  const brDoor=model({breakroom:true}).objects.find(o=>o.kind==='shutter'&&o.key==='breakroom')
  const doorRects=[]
  const dCtx=new Proxy({save(){},restore(){},fillRect(x,y,w,h){doorRects.push({x:brDoor.x+x,y:brDoor.y+y,w,h,fill:this.fillStyle})}},{get:(o,k)=>o[k]??(()=>{})})
  model({breakroom:true}).paint(dCtx,brDoor)
  assert.ok(doorRects.every(r=>r.x>=-84&&r.x+r.w<=-60),'closed breakroom door must not paint chevrons outside its frame')
})

test('The floor follows the shared game, chess moves, checker colors and crowns, and legacy tables',()=>{
  const state={},hotel=model(state),fixture=all('chess')[0]
  const gold='#f8cf65',ink='#120f23'
  function paint(){
    const pieces=[],rotations=[]
    const ctx=new Proxy({
      ellipse(x,y,r){pieces.push([(y+28)+(x+28)/8,r,this.fillStyle])},
      rotate(angle){rotations.push(angle)}
    },{get:(o,k)=>o[k]??(()=>{})})
    hotel.paint(ctx,fixture)
    return {pieces,rotations}
  }
  assert.equal(paint().pieces.length,32)
  const initial=tableStart(),chess=move(initial.chess,{from:52,to:36})
  state.chess={...initial,chess}
  const moved=paint()
  assert.ok(moved.pieces.some(([i,r,c])=>i===36&&r===3&&c===gold))
  assert.ok(!moved.pieces.some(([i])=>i===52))
  const board=Array(64).fill('.')
  board[1]='W';board[10]='b';board[49]='B';board[58]='w'
  state.chess={...state.chess,mode:'checkers',checkers:{...initial.checkers,board:board.join('')}}
  assert.deepEqual(paint().pieces.sort(([a],[b])=>a-b),[
    [1,3,gold],[1,1.5,ink],[10,3,ink],[49,3,ink],[49,1.5,gold],[58,3,gold]
  ])
  state.chess={...state.chess,mode:'chess'}
  assert.deepEqual(paint(),moved)
  state.chess={...chess,flipped:true}
  assert.deepEqual(paint(),{...moved,rotations:[Math.PI]})
})

test('Oracle • bounds(x,y) returns tight room plans for all 7 rooms (not exterior), immutable copies, and east-to-west Backroom south-wall fixture order (#28237)',()=>{
  const expected=[
    ['Arcade',-700,1000,{name:'Arcade',left:-1460,top:220,right:-72,bottom:1840}],
    ['Backroom',400,1300,{name:'Backroom',left:-72,top:780,right:840,bottom:1840}],
    ['Backroom',0,400,{name:'Backroom',left:-72,top:220,right:840,bottom:1840}],
    ['Atrium',-400,2200,{name:'Atrium',left:-1460,top:1840,right:840,bottom:2640}],
    ['Reception',-550,2950,{name:'Reception',left:-1460,top:2640,right:840,bottom:3792}],
    ['Bar',-400,4500,{name:'Bar',left:-1460,top:3792,right:840,bottom:5336}],
    ['Den',2000,800,{name:'Den',left:840,top:220,right:3072,bottom:1300}],
    ['Hall',1500,2800,{name:'Hall',left:840,top:220,right:3072,bottom:5336}],
    ['Hall',900,1500,{name:'Hall',left:840,top:220,right:3072,bottom:5336}],
  ]
  for(const [name,x,y,want] of expected){
    const got=bounds(x,y)
    assert.equal(room(x,y),name)
    assert.deepEqual(got,want,`tight bounds mismatch for ${name} at (${x},${y})`)
    got.left=-99999
    assert.deepEqual(bounds(x,y),want,`mutating returned bounds for ${name} must not corrupt floor plan`)
  }
  // Doc #1 & #28237 east-to-west South wall order: L-counter (SE corner) -> sink -> fridge.
  const shelves=all('shelf')
  const sink=all('sink')[0]
  const fridge=all('fridge')[0]
  const southCounter=shelves.find(s=>s.w>s.h)
  assert.ok(southCounter&&southCounter.x>sink.x&&sink.x>fridge.x,'Backroom south-wall fixtures run east->west: L-counter -> sink -> fridge')
})

