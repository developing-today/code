import {normalizeTable} from './backroom.mjs'
import {boothTone,design,hallFloor,setting} from './events.mjs'

// Fixed north. Locations are centres of footprints, not of the elevated sprite.
export const spawn = { x: -550, y: 2950 }
export const pitches = [
  { x: 1450, y: 1830, w: 800, h: 480 },
  { x: 2470, y: 1830, w: 800, h: 480 },
  { x: -780, y: 560, w: 660, h: 360 },
]
const plans = [
  ['Arcade', -1460, 220, -72, 1840],
  ['Backroom', -72, 220, 840, 1840],
  ['Atrium', -1460, 1840, 840, 2640],
  ['Reception', -1460, 2640, 840, 3792],
  ['Bar', -1460, 3792, 840, 5336],
  ['Den', 840, 220, 3072, 1300],
  ['Hall', 840, 220, 3072, 5336],
].map(([name,left,top,right,bottom])=>({name,left,top,right,bottom}))
const room = (x,y) => plans.find(p=>x>=p.left && (x<p.right || (p.right===3072 && x===3072)) && y>=p.top && (y<p.bottom || (p.bottom===5336 && y===5336)))?.name ?? (y<220?'Warehouse':'Hall')
const exterior = {left:-1460,top:220,right:3072,bottom:5336}
function bounds(x,y) {
  const name = room(x,y)
  if(name==='Backroom') return {...plans[1],top:y<780?220:780}
  const plan = plans.find(p=>p.name===name)
  return plan ? {...plan} : {...exterior}
}

const base = {
  ink:'#120f23', wood:'#783c3c', maple:'#c26b45', honey:'#ffb361', ivory:'#fff0c4',
  plum:'#442547', wine:'#922f4b', peach:'#e56758', rose:'#fd9380', mint:'#78f0bd',
  teal:'#237379', pine:'#17404b', neon:'#63f6f3', violet:'#926bff', metal:'#7b818e',
  stone:'#3a3647', dark:'#252237', gold:'#f8cf65', lime:'#8fd744',
}
export function floor(api) {
  const objects = [], p={...base,...api.palette}
  const place = (kind,x,y,w,h,label='',extra={}) => {
    const o={kind,x,y,w,h,label,solid:true,...extra}
    objects.push(o)
    return o
  }
  const dynamic=(o,when)=>Object.defineProperty(o,'solid',{enumerable:true,get:when})
  function wall(x,y,u,v) {
    const vertical=x===u&&y!==v
    const w=Math.abs(x-u)||20,h=Math.abs(y-v)||20,cy=(y+v)/2
    // Vertical walls sort at their north edge so characters along the whole span stay unoccluded.
    // Horizontal walls sort at the top of their 54px cutaway extrusion (preserving fridge paintY=1841 > 1786).
    const paintY=vertical?cy-h/2:cy-54
    return place('wall',(x+u)/2,cy,w,h,'',{paintY,vertical})
  }
  function shutter(key,x,y,w,h) {
    const door=place('shutter',x,y,w,h,'',{key})
    dynamic(door,()=>api.read?.(key,false)??false)
    Object.defineProperty(door,'paintY',{
      enumerable:true,
      get:()=>!door.solid?-1e9:(door.h>door.w?door.y-door.h/2:door.y-54)
    })
    // A closed service door is its own control. Once open, let taps walk
    // through it and leave closing to the existing occupancy timer.
    if(key==='breakroom'){
      let prompt='Open door'
      Object.defineProperty(door,'label',{
        enumerable:true,get:()=>door.solid?prompt:'',set:value=>{prompt=value||'Open door'}
      })
    }
  }
  // Envelope, maintenance passage, open-ended south partition, open NE den and locked room.
  wall(-1460,220,-1460,5336)
  wall(3072,220,3072,5336)
  wall(-1460,5336,3072,5336)
  wall(-1460,220,-72,220)
  const backroomNorthWestLip=wall(-72,220,-60,220); backroomNorthWestLip.backroomOnly=true
  const backroomNorthWall=wall(60,220,840,220); backroomNorthWall.backroomOnly=true
  wall(840,220,3072,220)
  wall(-72,220,-72,1250)
  wall(-72,1370,-72,1840)
  shutter('breakroom',-72,1310,20,120)
  const corridorWall=wall(72,220,72,780); corridorWall.backroomOnly=true
  const backroomCeilingWall=wall(72,780,840,780); backroomCeilingWall.backroomOnly=true
  wall(840,220,840,274)
  place('locked',840,310,20,72,'Locked',{paintY:274})
  wall(840,346,840,1840)
  wall(-1460,1840,-1180,1840)
  const atriumWall=wall(-348,1840,840,1840)
  shutter('arcade',-764,1840,832,20)
  place('button',-304,1880,32,24,'Shutter',{key:'arcade'})
  wall(-1460,2640,-72,2640)
  wall(-1460,3792,840,3792)
  shutter('den',1956,1300,2232,20)
  place('button',884,1340,32,24,'Shutter',{key:'den'})
  for(const x of [-1090,-480,240,1140,1630,2130,2630]) place('window',x,5306,230,20,'',{paintY:5283})
  for(const [x,y] of [[1450,259],[3001,3000],[3001,4710],[2480,259]]) place('fire',x,y,122,58)

  const seat=(x,y,tone='wine',extra={})=>place('chair',x,y,46,38,'Sit',{tone,facing:'s',...extra})
  const couch=(x,y,tone,facing='s')=>(facing==='e'||facing==='w'
    ?[-38,0,38].forEach(d=>seat(x,y+d,tone,{facing}))
    :[-46,0,46].forEach(d=>seat(x+d,y,tone,{facing})))
  function lounge(x,y,tone='wine',kind='table',booth) {
    const first=objects.length
    couch(x,y-84,tone,'s')
    // A raised tabletop overhangs its supporting base. The shared floor
    // model drives navigation, server validation and player collisions;
    // allow even large feet (13px radius) right up to the visible edge.
    const topW=116,topH=54,inset=13
    place(kind,x,y,topW-2*inset,topH-2*inset,kind==='cards'?'Cards':'',{topW,topH,surfaceHeight:25})
    seat(x-84,y+72,tone,{facing:'e'})
    seat(x+84,y+72,tone,{facing:'w'})
    if(booth)for(const o of objects.slice(first)){
      o.booth=booth
      if(o.kind==='table')o.label='Dress table'
    }
  }
  const plant=(x,y,size=1)=>place('plant',x,y,44*size,34*size,'',{size})
  const lamp=(x,y)=>place('lamp',x,y,26,23)
  plant(-1360,2720,.92)
  plant(-1360,2890,.86)
  plant(-1180,2740,1.15)
  plant(-960,2740,1.15)
  plant(-120,2560,.92)
  plant(-40,2710,.86)
  plant(110,2650,1.15)
  plant(-190,2850,1.12)
  lamp(-751,2840)
  lamp(-349,2840)
  place('desk',-550,2840,328,62,'Reception')
  lounge(-1130,3120,'teal','cards')
  lounge(-250,3390)
  lounge(368,3010,'teal')
  couch(-932,3618,'wine','n')
  plant(-1054,3618)
  lamp(-807,3618)
  couch(464,3580,'teal','n')
  place('bar',-100,4000,556,78,'Bar')
  for(let x=-310;x<=110;x+=84) seat(x,4084,'teal',{facing:'n'})
  place('shop',-1310,4580,184,108,'Shop')
  place('jukebox',-1140,3950,88,64,'Jukebox')
  for(const [i,x] of [-865,-278,294].entries()) {
    lounge(x,4480,'wine','cards','booth'+i)
    lounge(x,4980,'teal','table','booth'+(i+3))
    lamp(x+162,4396)
  }
  for(const x of [-1230,-960,-490,-278]) {
    plant(x,2570,1.12)
    plant(x-60,2570,.62)
    if(x!==-1230 && x!==-278) plant(x,1930,.94)
  }
  place('music',-1200,1910,176,58,'Compose')
  couch(-966,2030,'teal','s')
  couch(276,2080,'teal','s')
  place('pool',538,1200,122,226,'Pool',{surfaceHeight:32,backroomOnly:true})
  place('chess',550,1540,82,76,'Chess',{surfaceHeight:25,backroomOnly:true})
  seat(550,1468,'metal',{activity:'chess',facing:'s',backroomOnly:true})
  seat(550,1612,'metal',{activity:'chess',facing:'n',backroomOnly:true})
  place('crt',730,870,134,60,'Computer',{backroomOnly:true})
  seat(730,936,'metal',{activity:'crt',facing:'n',backroomOnly:true})
  place('shelf',726,1796,206,62,'',{backroomOnly:true})
  place('shelf',792,1697,72,136,'',{backroomOnly:true})
  place('sink',552,1796,132,62,'Sink',{backroomOnly:true})
  // paintY=1841 orders the fridge after the South wall cutaway extrusion (y=1840) so the lower handle stays unoccluded.
  place('fridge',446,1788,76,78,'Fridge',{paintY:1841,backroomOnly:true})
  let slot=0
  for(const [y,groups,count] of [[1450,[-1110,-445],3],[978,[-1210,-785,-360],2]]) {
    for(const cx of groups) for(const dy of [0,154]) for(let i=0;i<count;i++) {
      const list=Array.isArray(api?.catalog)?api.catalog:[]
      const rawCustom=Array.isArray(api?.arcadeLayout)?api.arcadeLayout[slot]:null
      const customId=typeof rawCustom==='string'?rawCustom:typeof rawCustom?.id==='string'?rawCustom.id:null
      const customGame=customId?list.find(g=>g?.id===customId):null
      const game=customGame||(list.length?list[slot%list.length]:undefined)
      place('cabinet',cx+156*(i-(count-1)/2),y+dy,62,48,game?.title??'Cabinet',{game,slot:slot++,facing:dy?'south':'north'})
    }
  }
  couch(-1300,490,'plum','s')
  couch(-254,490,'plum','s')
  lounge(1350,3060,'teal','table','booth6')
  lounge(2500,3170,'wine','table','booth7')
  lounge(2470,4700,'teal','table','booth8')
  for(const [x,y] of [[2050,830],[2860,802]]) lounge(x,y,'plum')
  for(const y of [550,910,2480,3780,4250,5090]) {
    couch(y<1300?1120:2850,y,'teal',y<1300?'e':'w')
    plant(y<1300?1120:2850,y-84)
  }
  for(const x of [1210,1700,2190]) couch(x,5120,'wine','n')
  for(const x of [2130,2320,2510]) seat(x,370,'plum',{facing:'s'})
  for(const x of [2030,2620,2890]) plant(x,1140)

  pitches.forEach(({x,y,w,h},i)=>{
    const t=y-h/2,b=y+h/2,l=x-w/2,r=x+w/2,gateKey='rails'+i
    function span(x1,y1,x2,y2,side='') {
      const key=side?'gate'+i+side:gateKey
      const gateLabel=side==='w'?'West gate':side==='s'?'South gate':side==='e'?'East gate':'Gate'
      const o=place(side?'gate':'rail',(x1+x2)/2,(y1+y2)/2,Math.abs(x1-x2)||10,Math.abs(y1-y2)||10,side?gateLabel:'',{key,gateKey})
      dynamic(o,()=>api.read(gateKey,true)&&(!side||api.read(key,true)))
      Object.defineProperty(o,'paintY',{
        enumerable:true,
        get:()=>!o.solid?-1e9:(o.h>o.w?o.y-o.h/2:o.y)
      })
    }
    const fieldId = i === 0 ? 'FieldA' : i === 1 ? 'FieldB' : 'FieldC'
    const fieldSlug = i === 0 ? 'a' : i === 1 ? 'b' : 'c'
    for(const edge of [l,r]) {
      const isWest = edge === l
      const goalDir = isWest ? -1 : 1
      const netW = 43, netH = 136, panelT = 4
      const cx = edge + (isWest ? -22 : 22)
      const side = isWest ? 'west' : 'east'
      const netId = `net_${fieldSlug}_${side}`
      place('net', cx, y, netW, netH, '', { solid: false, id: netId, fieldId, side, goalDir, paintY: y + netH / 2 + 1 })
      const backX = cx + goalDir * (netW / 2 - panelT / 2)
      place('net_panel', backX, y, panelT, netH, '', {
        solid: true, id: `${netId}_back`, netId, fieldId, side, goalDir, panel: 'back', height: 58, paintY: y - netH / 2,
      })
      place('net_panel', cx, y - netH / 2 + panelT / 2, netW, panelT, '', {
        solid: true, id: `${netId}_top`, netId, fieldId, side, goalDir, panel: 'top', height: 58, paintY: y - netH / 2 + panelT / 2,
      })
      place('net_panel', cx, y + netH / 2 - panelT / 2, netW, panelT, '', {
        solid: true, id: `${netId}_bottom`, netId, fieldId, side, goalDir, panel: 'bottom', height: 58, paintY: y + netH / 2 - panelT / 2,
      })
      if(!i) continue
      span(edge,t,edge,y-68)
      span(edge,y+68,edge,y+84)
      span(edge,y+84,edge,y+156,isWest?'w':'e')
      span(edge,y+156,edge,b)
    }
    if(!i) return
    span(l,t,r,t)
    span(l,b,x-48,b)
    span(x-48,b,x+48,b,'s')
    span(x+48,b,r,b)
    place('button',l-48,b+44,32,24,'Pitch rails',{key:gateKey})
  })

  // Paint seamless exterior void across the entire Backroom wing and northern
  // pocket when viewed from the hotel. Callers in the live render loop pass
  // { repaintAtrium: false, stopAtAtriumRim: true } so atriumWall never
  // overpaints actors standing south of y=1840.
  function coverInterior(c,x,y,w,h,alpha,opts={}){
    c.save()
    c.globalAlpha=alpha
    c.fillStyle='#130e22'
    c.fillRect(-62,154,892,opts?.stopAtAtriumRim?1620:1676)
    c.restore()
    if(opts?.repaintAtrium!==false) paint(c,atriumWall)
  }

  function draw(c,x,y,w,h,opts={}) {
    const hideBackroom=Boolean(opts?.hideBackroom)
    const l=x-w/2,t=y-h/2,r=x+w/2,b=y+h/2
    const box=(u,v,a,d,col)=>{c.fillStyle=col;c.fillRect(u,v,a,d)}
    const visible=(u,v,a,d)=>u-a/2<r&&u+a/2>l&&v-d/2<b&&v+d/2>t
    const tile={
      Hall:['#483141','#5a3e49',96,80], Reception:['#572f35','#8c5041',128,32],
      Bar:['#382639','#71403f',112,28], Atrium:['#163238','#255055',64,52],
      Backroom:['#323341','#4e505e',62,50], Arcade:['#231c3c','#2a2349',72,60],
      Den:['#191831','#262042',64,52]
    }
    c.save()
    for(const area of plans) {
      if(hideBackroom&&area.name==='Backroom')continue
      const {left,top,right,bottom,name}=area
      if(left>=r||top>=b||right<=l||bottom<=t)continue
      const [a,z,dx,dy]=tile[name],boards=dy<=32
      c.save()
      c.beginPath(); c.rect(left,top,right-left,bottom-top); c.clip()
      box(left,top,right-left,bottom-top,a)
      for(let j=Math.max(0,Math.floor((t-top)/dy));j*dy+top<Math.min(b,bottom);j++) {
        const v=j*dy+top, start=left-(boards?j%2*dx/2:0)
        for(let i=Math.max(0,Math.floor((l-start)/dx));i*dx+start<Math.min(r,right);i++) {
          const u=i*dx+start,k=(i*23+j*7+i*j)%17
          box(u,v,dx-2,dy-2,z)
          box(u,v,dx-2,3,'#fffed411')
          if(k<7)box(u,v,dx-2,dy-2,'#09092115')
          if(boards){
            box(u+6+k,v+9,28+k*2,2,'#45203937')
            box(u+dx-34-k,v+18,21+k,2,'#ffe5ad13')
            box(u+dx-8,v+6,3,3,'#441c3270')
          }else if(name==='Arcade'){
            box(u+31,v+21,3,13,'#7853b0');box(u+26,v+26,13,3,'#7853b0')
            box(u+10,v+46,4,4,'#d85795');box(u+51,v+11,4,4,'#46afae')
          }else if(k%4===0)box(u+4,v+4,5,5,'#fffed418')
        }
      }
      if(name==='Arcade'||name==='Atrium'||name==='Bar'||name==='Reception') {
        const hue=({Arcade:p.violet,Atrium:p.mint,Bar:p.honey,Reception:p.gold})[name]
        const accentW=name==='Reception'?-72-left:right-left
        box(left,top+18,accentW,4,hue)
        box(left,top+26,accentW,10,'#120f234c')
      }
      c.restore()
    }
    if(!hideBackroom)box(82,230,748,540,p.ink)
    // Inlaid carpets. Keep transit paths free of signage.
    function rug(cx,cy,a,d,tone) {
      if(!visible(cx,cy,a,d))return
      const u=cx-a/2,v=cy-d/2
      for(const [s,col] of [[0,p.ink],[3,tone],[10,p.honey],[13,tone],[20,'#43122f38']])box(u+s,v+s,a-2*s,d-2*s,col)
      for(let i=-1;i<=1;i+=2)for(let j=-1;j<=1;j+=2){
        const gx=cx+i*(a/2-30),gy=cy+j*(d/2-30)
        box(gx-3,gy-10,6,20,p.honey);box(gx-10,gy-3,20,6,p.honey)
      }
      c.save();c.translate(cx,cy);c.scale(1,.76);c.rotate(Math.PI/4)
      for(const [s,col] of [[68,'#ffd99937'],[61,tone],[50,'#43122f38'],[16,'#ffd99965']])box(-s,-s,2*s,2*s,col)
      c.restore()
    }
    hallFloor(c,p,design(api,'festival'),visible)
    rug(-550,2960,486,310,p.wine)
    rug(-100,4100,706,360,p.teal)
    for(const o of objects) if(o.kind==='table'||o.kind==='cards')rug(o.x,o.y,312,246,p[boothTone(api,o,3,'plum')])
    for(const {x:gx,y:gy,w:a,h:d} of pitches) {
      if(!visible(gx,gy,a+32,d+32))continue
      const u=gx-a/2,v=gy-d/2
      box(u-8,v-8,a+16,d+16,p.ink)
      for(let i=0;i<10;i++)box(u+a*i/10,v,a/10,d,i%2?'#236361':'#275b59')
      c.strokeStyle='#a4e9c7'; c.lineWidth=3
      c.strokeRect(u,v,a,d)
      box(gx-1,v,3,d,c.strokeStyle)
      c.beginPath(); c.arc(gx,gy,d/6,0,2*Math.PI); c.stroke()
      for(const edge of [u,u+a-108])c.strokeRect(edge,gy-112,108,224)
    }
    if(visible(2480,770,448,400)){
      const stage=api.stage?.(),night=api.night()
      const tones=[p.violet,p.wine,p.teal,p.plum]
      for(let i=0;i<8;i++)for(let j=0;j<8;j++){
        const u=2256+i*56,v=570+j*50
        box(u,v,53,47,night?tones[(i*3+j)%4]:p.stone)
        if(night && (i+j)%8===(stage?.tile??0))box(u+3,v+3,47,41,'#fff4cf32')
      }
    }
    c.restore()
  }

  let lastTable,table
  function paint(c,o,opts={}) {
    const {x,y,kind}=o,w=o.topW??o.w,h=o.topH??o.h
    const a=-w/2,b=-h/2
    if(kind==='cabinet'&&o.game) return api.cabinet(c,o)
    c.save()
    c.translate(x,y)
    function rect(u,v,z,d,col){c.fillStyle=col;c.fillRect(u,v,z,d)}
    function oval(u,v,rx,ry,col){c.fillStyle=col;c.beginPath();c.ellipse(u,v,rx,ry,0,0,Math.PI*2);c.fill()}
    function glow(u,v,r,col) {
      const grad=c.createRadialGradient(u,v,0,u,v,r)
      grad.addColorStop(0,col+'7c');grad.addColorStop(1,col+'00')
      rect(u-r,v-r,r*2,r*2,grad)
    }
    function sign(text,u,v,size,col=p.ivory){
      c.font='bold '+size+'px monospace'; c.textAlign='center'
      c.fillStyle=p.ink;c.fillText(text,u+2,v+2);c.fillStyle=col;c.fillText(text,u,v)
    }
    function block(u,v,z,d,e,top,face,rim=p.honey) {
      rect(u-2,v-e-2,z+4,d+e+4,p.ink)
      rect(u,v-e,z,d+e,face)
      rect(u,v-e,z,d,top)
      rect(u,v-e,z,3,rim)
      rect(u,v+d-e-3,z,3,'#16102c45')
      rect(u+z-5,v-e+3,5,d+e-3,'#09081b32')
    }
    function counter(e=36,top=p.maple,face=p.wood,rim=p.honey){
      block(a,b,w,h,e,top,face,rim)
      for(let i=a+6;i<a+w-18;i+=40){
        rect(i,b+h-e+5,Math.min(34,a+w-i-4),e-9,'#190e222f')
        rect(i,b+h-e+5,3,e-9,'#ffe19647')
      }
    }
    const chairLayer=kind==='chair'?(opts?.layer||''):''
    if(chairLayer!=='backrest'&&kind!=='wall'&&kind!=='shutter'&&kind!=='net'&&o.solid)rect(a+5,b+5,w,h,'#09081963')
    switch(kind) {
      case 'wall': {
        if(o.vertical??(w<h))block(a,b,w,h,23,p.stone,p.dark,p.metal)
        else {
          const ml=x-w/2<=-1460||x-w/2===840?10:0,mr=x+w/2>=3072||x+w/2===-72?10:0
          const mw=Math.max(0,w-ml-mr)
          block(a,b,w,h,54,p.stone,p.dark,p.metal)
          if(mw>0){
            rect(a+ml,b-27,mw,3,p.maple)
            rect(a+ml,b+7,mw,6,p.wood)
          }
          for(let i=a+ml+20;i<a+w-mr-12;i+=94)rect(i,b-23,7,30,p.stone)
        }
        break
      }
      case 'rail': case 'gate': case 'shutter': {
        const e=kind==='shutter'?75:26, hue=kind==='gate'?p.gold:kind==='shutter'?p.rose:p.neon
        if(!o.solid){
          if(kind==='shutter'&&o.key==='den'){
            rect(a,b+8,w,4,'#100d2438')
            break
          }
          if(kind==='shutter'&&h>w){
            rect(a-2,b,w+4,h,'#100d2455')
            rect(a-2,b,w+4,4,p.metal)
            rect(a-2,b+h-4,w+4,4,p.metal)
            rect(a+2,b+6,3,h-12,'#ffd99966')
            rect(a+w-5,b+6,3,h-12,'#ffd99966')
            break
          }
          rect(a,b,w,h,'#100d246a')
          if(h>w)rect(a,b,3,h,hue)
          else rect(a,b,w,3,hue)
          break
        }
        block(a,b,w,h,e,p.metal,p.stone,hue)
        for(let i=7;i<e;i+=8)rect(a,b+h-i,w,2,p.ink)
        if(kind==='gate')rect(-4,-16,8,9,hue)
        break
      }
      case 'net': {
        // Ground shadow footprint and translucent goal-interior floor pad.
        rect(a + 4, b + 4, w, h, '#09081952')
        rect(a, b, w, h, '#a4e9c72e')
        // Elevated roof netting mesh and ivory perimeter frame.
        const roofE = 26
        for (let i = 0; i < h; i += 12) rect(a, b + i - roofE, w, 1, '#fbffd566')
        for (let i = 0; i < w; i += 10) rect(a + i, b - roofE, 1, h, '#fbffd566')
        // Goal mouth posts connecting ground footprint to crossbar.
        const mouthX = (o.goalDir ?? 1) < 0 ? a + w - 4 : a
        rect(mouthX, b - roofE, 4, roofE + 4, p.ivory)
        rect(mouthX, b + h - roofE - 2, 4, roofE + 2, p.ivory)
        rect(mouthX, b - roofE, 4, h, p.ivory)
        break
      }
      case 'net_panel': {
        const e = 26
        if (o.panel === 'back') {
          rect(a, b - e, w, h + e, '#0c1f2448')
          for (let iy = 0; iy <= h; iy += 12) rect(a, b + iy - e, w, 2, '#fbffd5a8')
          for (let iz = 0; iz <= e; iz += 9) rect(a, b - iz, w, 1, '#fbffd580')
          rect(a, b - e, w, 4, p.ivory)
          rect(a, b - e, 4, e + 2, p.ivory)
          rect(a, b + h - e - 2, 4, e + 2, p.ivory)
        } else {
          // Top / bottom side netting panel extruded vertically to height e.
          rect(a, b - e, w, h + e, '#0c1f2444')
          for (let ix = 0; ix <= w; ix += 10) rect(a + ix, b - e, 2, h + e, '#fbffd5a0')
          for (let iz = 0; iz <= e; iz += 8) rect(a, b + h - iz, w, 1, '#fbffd588')
          rect(a, b - e, w, 4, p.ivory)
          rect(a, b - e, 4, h + e, p.ivory)
          rect(a + w - 4, b - e, 4, h + e, p.ivory)
        }
        break
      }
      case 'button':
        counter(30,p.stone,p.dark,p.metal)
        oval(0,-30,11,8,p.ink)
        oval(0,-32,9,6,p.mint)
        break
      case 'locked':
        if(h>w){
          block(a,b,w,h,23,p.wood,p.wood,p.honey)
          rect(a+3,b-15,w-6,h-8,p.dark)
          rect(a+w-6,2,5,9,p.gold)
        }else{
          block(a,b,w,h,80,p.wood,p.wood,p.honey)
          rect(-24,-62,48,38,p.dark);rect(18,-15,9,5,p.gold)
        }
        break
      case 'chair': {
        const color=p[boothTone(api,o,0,o.tone)]
        const rim=p[o.tone==='metal'?'ivory':o.tone==='teal'?'mint':'rose']
        const facing=o.facing||'s'
        if(facing==='n'){
          if(chairLayer!=='backrest'){
            block(a+2,b+2,w-4,h-4,14,color,p.dark,color)
          }
          if(chairLayer!=='base'){
            block(a,b+h-7,w,11,33,color,color,rim)
            rect(a+5,b+h-11,w-10,4,'#0002')
            rect(a+5,b+h-30,w-10,12,'#ffedcf27')
          }
        }else if(facing==='e'){
          block(a+2,b+2,w-4,h-4,14,color,p.dark,color)
          block(a-2,b,11,h,33,color,color,rim)
          rect(a+9,b+4,4,h-8,'#0002')
          rect(a+1,b-22,5,h-8,'#ffedcf27')
        }else if(facing==='w'){
          block(a+2,b+2,w-4,h-4,14,color,p.dark,color)
          block(a+w-9,b,11,h,33,color,color,rim)
          rect(a+w-13,b+4,4,h-8,'#0002')
          rect(a+w-6,b-22,5,h-8,'#ffedcf27')
        }else{
          block(a+2,b+2,w-4,h-4,14,color,p.dark,color)
          block(a,b-4,w,11,33,color,color,rim)
          rect(a+5,b+3,w-10,4,'#0002')
          rect(a+5,b+8,w-10,12,'#ffedcf27')
        }
        break
      }
      case 'lamp':
        oval(0,0,14,7,p.ink);rect(-3,-68,6,68,p.honey)
        glow(0,-62,100,p.honey)
        rect(-22,-68,44,16,p.honey);rect(-17,-82,34,22,p.gold)
        rect(-13,-80,26,16,p.ivory)
        break
      case 'plant':
        c.scale(o.size,o.size)
        block(-18,-12,36,24,18,p.wood,p.maple,p.honey)
        oval(0,-18,16,9,p.ink)
        for(let i=0;i<9;i++){
          c.save();c.translate(0,-20);c.rotate(Math.sin(i*13+x)*1.15)
          const n=24+(i*11%32)
          rect(-2,-n,4,n,p.pine)
          rect(-10,-n-6,20,18,p.pine)
          rect(-7,-n-12,14,21,[p.teal,'#46aa77',p.lime][i%3])
          rect(-3,-n-17,6,24,'#e8ffc443')
          c.restore()
        }
        break
      case 'desk': case 'bar': case 'shop': {
        counter(42)
        rect(a+6,b-34,w-12,5,p.wood)
        rect(a+6,b-27,w-12,2,p.honey)
        const title=kind==='desk'?'R E C E P T I O N':kind==='bar'?'S O U T H   B A R':'TRADE'
        block(-84,b+10,168,7,56,p.wood,p.plum,p.gold)
        sign(title,0,b-7,15,p.gold)
        if(kind==='desk') {
          block(-142,-46,47,27,5,p.pine,p.dark,p.mint)
          rect(-139,-46,40,17,p.ivory)
          for(let i=0;i<4;i++)rect(-135,-44+i*4,20+i*3,2,p.maple)
          oval(118,-38,18,8,p.wood)
          oval(118,-43,14,10,p.gold);rect(116,-57,4,6,p.ivory)
          rect(110,-49,6,4,p.ivory)
          rect(-75,-5,150,28,p.dark);sign('✦   S U P E R   ✦',0,14,14,p.honey)
        } else for(let i=0;i<7;i++) {
          const u=a+12+i*21,v=i%2?-23:-34
          rect(u,v-16,14,20,[p.wine,p.pine,p.violet][i%3])
          rect(u+4,v-23,6,9,p.mint);rect(u+2,v-11,10,6,p.ivory)
        }
        break
      }
      case 'table': case 'cards': case 'chess': {
        counter(25)
        if(kind==='chess') {
          c.translate(0,-25)
          // Use the same snapshot as the open table. Validate once per shared edit.
          const current=api.read('chess',null)
          if(!table||current!==lastTable){
            table=normalizeTable(current)
            lastTable=current
          }
          const checkers=table.mode==='checkers'
          const {board,flipped}=checkers?table.checkers:table.chess
          if(flipped)c.rotate(Math.PI)
          for(let i=0;i<8;i++)for(let j=0;j<8;j++){
            rect(i*8-32,j*8-32,8,8,(i+j)%2?p.pine:p.ivory)
            const piece=board[j*8+i]
            if(piece==='.')continue
            const light=checkers?piece.toLowerCase()==='w':piece===piece.toUpperCase()
            oval(i*8-28,j*8-28,3,3,light?p.gold:p.ink)
            if(checkers&&piece===piece.toUpperCase())oval(i*8-28,j*8-28,1.5,1.5,light?p.ink:p.gold)
          }
        } else if(kind==='cards') {
          rect(a+6,b-19,w-12,h-12,p.teal)
          setting(api,p,o,rect)
          for(let j=-1;j<=1;j++){
            rect(j*18-7,-36,14,22,p.ivory)
            rect(j*18-3,-28,6,6,j?p.wine:p.ink)
          }
        }else if(!setting(api,p,o,rect)){
          block(-28,-28,39,26,4,p.plum,p.wine,p.gold)
          oval(26,-21,11,7,p.ivory);oval(26,-25,8,5,p.wood)
        }
        break
      }
      case 'pool':
        counter(32)
        rect(a+7,b-25,w-14,h-14,p.pine)
        rect(a+12,b-20,w-24,h-24,'#28835d')
        for(const i of [-1,1])for(const j of [-1,0,1])oval(i*49,-32+j*102,7,7,p.ink)
        {
          const balls=api.read('pool',{}).balls
          if(Array.isArray(balls)) {
            const colors=[p.ivory,p.gold,'#3056be',p.peach,p.violet,p.maple,p.teal,p.wine,p.ink]
            balls.forEach((v,i)=>{if(v)oval((v[1]-190)*.31,-32+(v[0]-340)*.34,4,4,colors[i>8?i-8:i])})
          }else{
            oval(0,-83,4,4,p.ivory)
            for(let j=0;j<5;j++)for(let i=0;i<=j;i++)oval((i-j/2)*8,12+j*7,4,4,[p.wine,p.gold,p.neon,p.violet,p.ink][(i+2*j)%5])
          }
        }
        break
      case 'shelf': case 'sink':
        counter(31,p.metal,p.stone,p.ivory)
        if(kind==='sink'){
          rect(-50,-54,100,47,p.ink);rect(-45,-50,90,39,p.stone)
          oval(0,-28,6,5,p.ink);rect(-7,-75,14,14,p.ivory);rect(-4,-72,8,36,p.metal)
        }
        break
      case 'fridge': {
        block(a,b,w,h,94,p.ivory,p.metal,p.ivory)
        // Wall outlet & plugged-in cord on the South wall immediately west of the fridge (world x=366..408, y=1748..1772; clear of open door world x=386..408, y=1722..1834 and South wall rim y=1774).
        rect(-80,-40,16,22,p.ivory);rect(-76,-35,3,5,p.ink);rect(-69,-35,3,5,p.ink)
        rect(-76,-28,8,8,p.dark);rect(-73,-20,3,4,p.ink);rect(-73,-19,35,3,p.ink)
        if(api.read('fridge',{}).open) {
          rect(a+6,-49,w-12,84,p.stone)
          for(let i=-26;i<=25;i+=24)rect(a+6,i,w-12,4,p.ivory)
          block(a-20,-56,18,100,8,p.ivory,p.metal,p.ivory)
        }else{
          rect(a,-24,w,5,p.stone);rect(a+9,-15,6,33,p.ivory)
        }
        break
      }
      case 'crt':
        counter(28,p.metal,p.dark,p.ivory)
        // Wall outlet anchored flush on the Backroom north wall (world y=764..790) with two stacked vertical grounded slot pairs & unplugged dangling cord/plug on the LEFT (matching backroom.mjs:610-658).
        rect(-94,-106,16,26,p.ivory)
        rect(-90,-101,2,5,p.ink);rect(-84,-101,2,5,p.ink)
        rect(-90,-91,2,5,p.ink);rect(-84,-91,2,5,p.ink)
        rect(-68,-12,14,3,p.ink);rect(-68,-12,3,26,p.ink);rect(-82,11,17,3,p.ink)
        rect(-92,8,10,9,p.dark);rect(-96,10,4,2,p.metal);rect(-96,14,4,2,p.metal)
        // Cream desktop tower, CRT monitor, keyboard, and right-side mousepad/ball mouse.
        block(-54,-49,73,29,14,p.ivory,'#c6b998',p.ivory)
        block(-50,-58,59,27,44,p.ivory,'#c6b998',p.ivory)
        rect(-45,-72,49,34,p.stone);rect(-42,-69,43,27,p.ink)
        rect(-50,-19,74,17,p.ivory)
        for(let i=0;i<11;i++)for(let j=0;j<3;j++)rect(-47+i*6,-17+j*5,4,3,p.metal)
        rect(32,-28,27,24,p.pine);oval(45,-17,6,9,p.ivory)
        // Tapered steel wastebasket on the LEFT of the CRT desk (world x=606..630, strictly west of deskLeft=663 and dangling plug x=634).
        oval(-112,6,11,6,p.metal)
        c.fillStyle=p.metal;c.beginPath();c.moveTo(-124,-20);c.lineTo(-100,-20);c.lineTo(-103,6);c.lineTo(-121,6);c.closePath();c.fill()
        oval(-112,-20,12,6,p.stone)
        break
      case 'window':
        block(a,b,w,h,72,p.wood,p.pine,p.maple)
        for(let i=0;i<4;i++) {
          const u=a+6+i*56
          rect(u,-56,50,58,api.night()?'#25316d':'#8acdcf')
          rect(u,-56,7,58,'#ffffff2c')
          rect(u,-11,50,13,p.teal)
          rect(u,-35,50,4,p.wood)
        }
        break
      case 'music': case 'jukebox':
        counter(48,p.wine,p.plum,p.honey)
        glow(0,-66,98,p.rose)
        block(a+4,b+6,w-8,12,54,p.peach,p.dark,p.gold)
        if(kind==='music'){
          for(let i=0;i<20;i++){
            rect(a+8+i*8,-52,7,24,p.ivory)
            if(i%7!==2&&i%7!==6)rect(a+13+i*8,-52,5,13,p.ink)
          }
          sign('♫  STUDIO  ♫',0,5,14,p.mint)
        }else{
          for(const [radius,col] of [[34,p.gold],[29,p.rose],[22,p.ink],[15,p.violet],[6,p.ivory]])oval(0,-68,radius,radius,col)
          for(let i=0;i<7;i++)rect(-27+i*8,-9,5,32,i%2?p.honey:p.peach)
        }
        break
      case 'fire':
        counter(50,p.stone,p.dark,p.metal)
        rect(-46,-42,92,66,p.ink);glow(0,-15,158,p.peach)
        for(let i=0;i<10;i++){
          const n=14+Math.round(10+10*Math.sin(i*7+(api.stage?.()?.still?0:Date.now()/150)))
          rect(-39+i*8,18-n,9,n,p.peach)
          rect(-39+i*8,18-n/2,9,n/2,p.gold)
        }
        break
      default: counter()
    }
    c.restore()
  }
  function setPalette(nextPalette){
    for(const k of Object.keys(p))delete p[k]
    Object.assign(p,base)
    if(nextPalette&&typeof nextPalette==='object'){
      for(const [k,v] of Object.entries(nextPalette)){
        if(v!==undefined&&k!=='__proto__')p[k]=v
      }
    }
  }
  return {objects,room,bounds,draw,paint,coverInterior,setPalette}
}
