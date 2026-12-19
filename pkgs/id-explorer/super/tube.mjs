// North freight floor. Grid Y grows north, world Y grows south.
const W = 1088, H = 896, BANK = 24, MAX = 2 ** 31 - 1
const key = ({x,y}) => x + ',' + y
const dot = ({x,y}) => x + '. ' + y + '.'
const dist = (a,b) => Math.hypot(a.x-b.x,a.y-b.y)
const clamp = t => Math.min(1,Math.max(0,t))
const smooth = t => clamp(t)**2 * (3-2*clamp(t))
const cell = (x,y) => ({x:Math.max(0,Math.round(x/W)),y:Math.max(0,Math.round(-y/H))})
const entry = p => !(p.x%4 || p.y%4)
// Version 1 trip replay. An accepted start event contains the original feet
// (x,y) plus [serverMs,fromX,fromY,toX,toY,returnBit]. Sample at the desired
// clock in milliseconds until a finish, cancel, correction or leave supersedes
// it. No frame-by-frame coordinates or browser clocks enter the room log.
function approach(start,from,back) {
  const path=[]
  // Route around the map pedestal before entering the tube.
  if(!back && start.x>=from.x+79 && start.y>from.y+41) {
    const side=start.y>=from.y+73?116:26
    if(start.x>from.x+135)path.push({x:from.x+162,y:from.y+side})
    path.push({x:from.x+64,y:from.y+side})
  }
  path.push(from)
  return path
}
function flight(from,to,t,still) {
  if(still||t>=5.1) {
    const {x,y}=t<3.65?from:to
    return {x,y}
  }
  const across=smooth((t-1.17)/1.65),sign=Math.sign(to.x-from.x)||1
  return {
    x:from.x+(to.x-from.x)*across+sign*(90*smooth((t-.92)/.45)-180*across+90*smooth((t-3.38)/.48)),
    y:from.y+(to.y-from.y)*across-128*smooth((t-.36)/.88)+128*smooth((t-2.71)/.7)
  }
}
export function replayTrip(person,now,still=false) {
  if(!person||!Number.isFinite(person.x)||!Number.isFinite(person.y))
    return {x:Number.isFinite(person?.x)?person.x:0,y:Number.isFinite(person?.y)?person.y:0,moving:false,ride:null}
  if(!Number.isFinite(now)||!Array.isArray(person.trip)||person.trip.length!==6)return person
  for(let i=0;i<6;i++)if(!Object.hasOwn(person.trip,i)||typeof person.trip[i]!=='number'||!Number.isFinite(person.trip[i]))return person
  const [start,x,y,u,v,back]=person.trip
  if(now<start||now-start>120000)return person
  const fallback=()=>({x:person.x,y:person.y,moving:false,ride:null})
  const from={x,y,kind:back?'iris':'tube'},to={x:u,y:v,kind:back?'tube':'iris'}
  if(!Number.isFinite(to.x-from.x)||!Number.isFinite(to.y-from.y))return fallback()
  let left=(now-start)*.22,point=person
  for(const next of approach(person,from,back)) {
    const d=dist(next,point)
    if(!Number.isFinite(d))return fallback()
    if(left<d){
      const ratio=left/d
      const nx=point.x+(next.x-point.x)*ratio,ny=point.y+(next.y-point.y)*ratio
      if(!Number.isFinite(nx)||!Number.isFinite(ny))return fallback()
      return {...person,x:nx,y:ny,moving:true}
    }
    left-=d
    point=next
  }
  const t=left/220
  const pos=flight(from,to,t,still)
  if(!Number.isFinite(t)||!Number.isFinite(pos.x)||!Number.isFinite(pos.y))return fallback()
  return {...person,...pos,moving:false,ride:t<5.1?{from,to,t,still}:null}
}
// Mirror of avatars/sprites-25d.mjs SCALE_FACTORS; keep inline until build-starter.sh + sw.mjs stage it.
const SCALE_FACTORS = Object.freeze({ small: 0.82, medium: 1.0, large: 1.28 })
export function smooshScale(scaleClass='medium',squash=0) {
  const s=clamp(Number.isFinite(squash)?squash:0)
  const kind=typeof scaleClass==='string'&&Object.hasOwn(SCALE_FACTORS,scaleClass)?scaleClass:'medium'
  const factor=SCALE_FACTORS[kind]
  if(factor<=1||s===0)return {x:1,y:1}
  return {x:1+(1/factor-1)*s,y:1+(factor-1)*0.64*s}
}
export function rideStage(t) {
  if(t<0)return 'approach'
  if(t<0.36)return 'seal'
  if(t<0.96)return 'lift'
  if(t<1.17)return 'turn_in'
  if(t<2.62)return 'cruise'
  if(t<2.71)return 'turn_out'
  if(t<3.39)return 'plunge'
  if(t<3.6)return 'underground'
  if(t<3.86)return 'iris_open'
  if(t<4.1)return 'delay'
  if(t<5.1)return 'rise'
  return 'done'
}
export function address(x,y) {
  if (![x,y].every(n => /^-?\d+$/.test(n) && +n>=0 && +n<=MAX)) return null
  const nx=+x||0, ny=+y||0
  return nx%4===3 && ny%4===3 ? null : {x:nx,y:ny}
}
// Square shells over 4×4 districts preserve locality. No 2-D catalogue materialization.
export function directory(index) {
  const n = Math.floor(index/BANK), d = Math.floor(n/15), r = Math.floor(Math.sqrt(d))
  const a = d-r*r
  return {x:4*(a<=r?r:2*r-a)+(n%15)%4, y:4*Math.min(a,r)+Math.floor(n%15/4)}
}
function first({x,y}) {
  const a=Math.floor(x/4), b=Math.floor(y/4), r=Math.max(a,b)
  // Never compute a lossy index. These districts contain only secondary copies.
  if (r>100000) return Infinity
  return ((r*r+(a>=b?b:2*r-a))*15+y%4*4+x%4)*BANK
}
// A duplicate can carry a reproducible machine deal. Never rewrite the
// primary index, personal app URLs or an unreviewed game's launch parameters.
const fixedDeal=new Set(['asteroids','freecell','klondike','spider','minesweeper','backgammon','hearts','bridge'])
export function machine(game,p,slot) {
  const digit=(Math.imul(p.x,3571)^Math.imul(p.y,1031)^Math.imul(slot+1,65537))>>>0
  if(!(digit&2))return game
  const seed=digit%998+1
  if(game.id==='rally')return {...game,seed,title:'Rally · Serve '+seed}
  if(game.id==='lanterns')return {...game,mirror:true,title:'Lanterns · Mirror'}
  if(!fixedDeal.has(game.id)||!game.launch?.startsWith('/try/player/?'))return game
  const url=new URL(game.launch,'https://super.invalid')
  if(url.searchParams.get('app')!==game.id||url.searchParams.has('seed')||
     [...url.searchParams.keys()].some(k=>k!=='app')||url.hash)return game
  url.searchParams.set('seed',String(seed))
  return {...game,seed,launch:url.pathname+url.search,title:game.title+' · Deal '+seed}
}
function tile(p, catalog) {
  const X=p.x*W, Y=-p.y*H, items=[]
  function add(kind,label,x,y,w,h,extra={}) {
    items.push({kind,label,x:X+x,y:Y+y,w,h,station:p,solid:true,...extra})
  }
  if (entry(p)) {
    add('tube','Tube',0,0,64,46,{solid:false})
    add('terminal','Map',114,73,42,36)
  }
  if (address(p.x,p.y)) {
    add('iris',dot(p),entry(p)?-112:0,0,60,40,{solid:false})
    const start=first(p)
    for (let i=0;i<BANK && catalog.length;i++) {
      const index=start+i, primary=index<catalog.length
      const base=catalog[primary?index:((Math.imul(p.x,193)+Math.imul(p.y,311)+i*17)>>>0)%catalog.length]
      const game=primary?base:machine(base,p,i)
      const x=(i%6<3?-300:300)+(i%3-1)*80, y=(i<12?-232:p.y?232:132)+(i%12<6?-33:33)
      add('cabinet',game.title,x,y,50,48,{game,primary,slot:i})
    }
  } else {
    for(const dx of [-280,280]) for(const dy of [-210,210]) add('shelf','',dx,dy,268,64)
  }
  add('shelf','',-362,30,158,54)
  add('crate','',386,-14,66,58)
  add('crate','',448,16,52,44)
  return items
}
function box(c,x,y,w,h,color) {
  c.fillStyle=color
  c.fillRect(x,y,w,h)
}
function oval(c,x,y,w,h,color) {
  c.fillStyle=color
  c.beginPath()
  c.ellipse(x,y,w,h,0,0,Math.PI*2)
  c.fill()
}
function lettering(c,s,x,y,size,color,width=230) {
  c.textAlign='center'
  c.fillStyle=color
  c.font='bold '+size+'px monospace'
  c.fillText(s,x,y,width)
}
function drawItem(c,o,active,open,shut,time) {
  c.save()
  c.translate(o.x,o.y)
  const lamp='#7bf8c0', silver='#b4c6cc', iron='#53657a', dark='#101c2a'
  oval(c,4,11,o.w*.64,o.h*.54,'#0005')
  if (o.kind==='cabinet') {
    const accent='hsl('+((o.slot*51+o.station.x*93+o.station.y*7)%360)+' 88% 66%)'
    box(c,-25,-55,50,74,dark)
    box(c,-23,-54,46,72,'#30425a')
    box(c,-22,-50,44,14,accent)
    lettering(c,o.label.slice(0,12),0,-40,9,dark,42)
    box(c,-19,-34,38,27,'#081327')
    box(c,-16,-31,32,21,active?accent:'#183148')
    for(let i=0;i<6;i++) box(c,-14+i*5,-16-(i+o.slot)%4*3,4,4,active?dark:accent)
    box(c,-25,-5,50,8,iron)
    box(c,-16,-8,2,7,silver)
    oval(c,-15,-9,3,3,'#f67867')
    for(let i=0;i<3;i++) oval(c,6+i*6,-2-i,2,2,lamp)
    box(c,-10,6,20,10,dark)
    box(c,4,8,2,6,accent)
    if(active) lettering(c,o.label,0,-63,13,lamp,100)
  } else if(o.kind==='iris') {
    oval(c,0,0,38,25,iron)
    oval(c,0,0,34,22,dark)
    c.save()
    c.scale(1,.62)
    for (let i=0;i<10;i++) {
      c.rotate(Math.PI/5)
      c.beginPath()
      c.moveTo(open*22,0)
      c.lineTo(30,-1)
      c.lineTo(25,16)
      c.lineTo(open*18,open*12)
      c.fillStyle=i%2?'#6c8192':'#8795a3'
      c.fill()
      box(c,32,-1,4,3,lamp)
    }
    c.restore()
    lettering(c,o.label,0,40,13,silver)
  } else if(o.kind==='tube') {
    oval(c,0,0,40,24,iron)
    oval(c,0,-3,35,20,dark)
    oval(c,0,-4,30,16,'#285561')
    box(c,-34,-137,68,137,'#a7ffff20')
    for(const s of [-1,1]) {
      box(c,s*33-2,-145,4,147,silver)
      box(c,s*24-2,-123,4,122,'#c3fcff6b')
      box(c,s<0?-32:32-shut*32,-98,32*shut,103,'#90d3d5b0')
    }
    for(const y of [-141,-110]) {
      oval(c,0,y,39,12,iron)
      oval(c,0,y-5,39,11,silver)
      oval(c,0,y-6,33,8,dark)
    }
    for(let i=-2;i<=2;i++) box(c,i*9-3,-103,6,4,shut?'#ffc868':lamp)
  } else if(o.kind==='terminal') {
    oval(c,0,4,25,12,iron)
    box(c,-8,-180,16,185,iron)
    box(c,-6,-180,3,180,silver)
    box(c,-22,-80,46,64,dark)
    box(c,-24,-82,46,64,silver)
    box(c,-20,-78,38,50,'#082922')
    for(let i=-12;i<=12;i+=8) {
      box(c,i,-74,1,42,'#29644c')
      box(c,-16,i-54,30,1,'#29644c')
    }
    box(c,-16,-76+time*20%44,30,1,lamp)
    lettering(c,'MAP',-1,-51,13,lamp)
    box(c,-17,-25,12,4,iron)
    box(c,11,-25,5,4,'#ef802e')
  } else {
    const count=o.kind==='crate'?1:Math.round(o.w/48), w=o.w/count
    for(let i=0;i<count;i++) {
      const x=i*w-o.w/2
      box(c,x,-36,w-2,55,'#714e3c')
      box(c,x,-36,w-2,14,'#cda067')
      box(c,x+3,-20,w-8,34,'#9d714b')
      box(c,x+w/2-4,-36,8,52,'#d2af7a')
      box(c,x+5,-16,13,9,'#eadbc2')
      if(count>1) box(c,x,-1,w,5,iron)
    }
  }
  c.restore()
}

export function warehouse(api) {
  const player=api.player, catalogue=api.catalog, tiles=new Map()
  const blank=()=>({entries:{},marks:{},visited:{},warned:false})
  let prefs=api.local('transit.v1',blank())
  let lastStops=null
  function registered() {
    const remote=api.freight?.()
    if(!remote)return prefs.entries
    if(remote!==lastStops){
      // Existing v1 keys are already scoped to a Launchpad profile. Never
      // import unbound guest data after the visitor key was replaced.
      if(prefs.actor!==remote.actor){
        if(prefs.actor||!remote.legacy)prefs=blank()
        prefs.actor=remote.actor
        taps=0;last=0
      }
      lastStops=remote
      for(const p of remote.entries)prefs.entries[key(p)]=p
      prefs.warned||=remote.warned
      save()
    }
    const list=Object.fromEntries(remote.entries.map(p=>[key(p),p]))
    if(remote.rescue&&!remote.entries.length)list['0,0']={x:0,y:0}
    return list
  }
  const save=()=>api.save('transit.v1',prefs)
  let count=catalogue.length, taps=0, last=0, trip=null, time=0
  const get=p=>{
    if(count!==catalogue.length){tiles.clear(); count=catalogue.length}
    const k=key(p)
    if(!tiles.has(k)){
      if(tiles.size>=48) tiles.delete(tiles.keys().next().value)
      tiles.set(k,tile(p,catalogue))
    }
    return tiles.get(k)
  }
  function visible(x,y,w,h,visit) {
    const a=cell(x-w/2,y+h/2), b=cell(x+w/2,y-h/2)
    for(let i=a.x;i<=Math.min(MAX,b.x);i++)
      for(let j=a.y;j<=Math.min(MAX,b.y);j++) visit({x:i,y:j})
  }
  function objects(x,y) {
    const all=[]
    visible(x,y,312,312,p=>all.push(...get(p)))
    return all
  }
  const remote=()=>api.people().filter(u=>Number.isFinite(u.x)&&Number.isFinite(u.y)&&u.y<=220&&u.x>=-544)
  function activity(people) {
    const busy=new Map()
    for(const u of people) {
      if(!u.game)continue
      const id=u.game?.id??u.game
      if(!busy.has(id))busy.set(id,[])
      busy.get(id).push(u)
    }
    return o=>busy.get(o.game.id)?.some(u=>dist(u,o)<115)
  }
  function draw(c,x,y,w,h) {
    const visitors=remote(),rides=visitors.filter(u=>u.ride).map(u=>u.ride)
    if(trip)rides.push(trip)
    const people=visitors.filter(u=>u.game && Math.abs(u.x-x)<w/2+200 && Math.abs(u.y-y)<h/2+200)
    const live=activity(people), queue=[]
    c.save()
    visible(x,y,w+260,h+380,p=>{
      const X=p.x*W,Y=-p.y*H
      c.save()
      c.translate(X,Y)
      box(c,-544,-448,W,p.y?H:668,'#203244')
      for(let i=-544;i<544;i+=68) box(c,i,-448,1,p.y?H:668,'#293e51')
      for(let i=-448;i<(p.y?448:220);i+=64) box(c,-544,i,W,1,'#293e51')
      for(const side of [-1,1]) {
        for(let i=-530;i<544;i+=68) box(c,i,side*112,32,3,'#b99c59')
        box(c,side*160,-448,3,p.y?H:668,'#4d6e7a')
        lettering(c,dot(p),side*290,102,30,'#506575')
      }
      if(!p.x) box(c,-544,-448,16,p.y?H:668,'#53657a')
      if(!p.y) {
        box(c,-544,208,p.x?W:484,12,'#53657a')
        if(!p.x) box(c,60,208,484,12,'#53657a')
      }
      c.restore()
      for(const o of get(p)) if(Math.abs(o.x-x)<=w/2+170 && Math.abs(o.y-y)<=h/2+185) queue.push(o)
    })
    // Put the painted floor underneath all racks, including pillars spanning tiles.
    for(const o of queue.sort((a,b)=>a.y-b.y)) {
      let a=0,b=0
      if(o.kind==='tube'||o.kind==='iris')for(const r of rides) {
        if(r.from.kind===o.kind&&dist(r.from,o)<1)a=Math.max(a,clamp(r.t*3)*clamp((1.5-r.t)*3))
        if(r.to.kind===o.kind&&dist(r.to,o)<1)b=Math.max(b,clamp((r.t-3.3)*3)*clamp((5.1-r.t)*3))
      }
      drawItem(c,o,o.game&&live(o),Math.max(a,b),Math.max(a,b),time)
    }
    c.restore()
  }

  function signal(phase) {
    api.transit?.({phase,source:trip.from.station,target:trip.to.station,returning:trip.from.kind==='iris'})
  }
  function begin(o,target) {
    if(!api.online()) {api.say('Maintenance'); return}
    const returning=o.kind==='iris'
    if(returning){
      let stops
      try{stops=registered()}catch{api.say('Maintenance');return}
      if(!stops[key(target)]) return
    }
    const from=get(o.station).find(v=>v.kind===(returning?'iris':'tube'))
    const to=get(target).find(v=>v.kind===(returning?'tube':'iris'))
    if(!from||!to) return
    api.close()
    const start={x:player.x,y:player.y}, path=approach(start,from,returning)
    const still=globalThis.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches
    trip={from,to,start,path,still,t:-1,opposed:0,changes:0,prev:null}
    api.sound('click')
    signal('start')
  }

  function map(o,mode) {
    const s=o.station, k=key(s), back=mode==='return', full=mode==='map'
    if(full){taps=0;last=0}
    const confirmed=registered()
    let message='WELCOME'
    if(full&&!confirmed[k]&&!prefs.entries[k]){
      message=Object.keys(prefs.entries).length?'REGISTERED':'INITIALIZED'
      prefs.entries[k]=s
      save()
    }
    const panel=api.panel('FREIGHT  /  '+dot(s))
    if(full)api.contacts?.protect()
    panel.innerHTML=`<style>
    .freight{width:min(100%,340px);margin:auto;box-sizing:border-box;border:7px ridge #859796;border-radius:8px;background:#031b14;color:#84ffb0;padding:10px;font:14px/1.5 ui-monospace,monospace;box-shadow:inset 0 0 25px #000}
    .freight canvas{display:block;width:100%;aspect-ratio:1.22;background:#041a12;cursor:crosshair}
    .freight :is(input,button){background:#102d21;color:inherit;font:inherit;min-height:40px;border-radius:3px;border:1px solid #42845e;padding:4px;min-width:0;box-sizing:border-box;touch-action:manipulation}
    .freight button:hover,.freight button:focus-visible{background:#206041}
    .freight form{display:flex;align-items:center;gap:5px;margin-block:6px}
    .freight form input{font-size:16px;width:calc(2ch + 10px);text-align:right;flex:none}
    .freight form button{flex:auto}
    .freight [role=status]{overflow-wrap:anywhere;min-height:1.6em;color:#c1ffbc}
    .freight nav{max-height:154px;overflow:auto}
    .freight nav button{width:100%;display:block;text-align:left;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
    .freight [type=search]{width:100%;margin-bottom:5px;font-size:16px}
    .freight aside{display:flex;gap:4px;flex-wrap:wrap}
    .freight aside button{flex:1}
    .freight [hidden]{display:none}
    </style>
    <section class="freight">
    <div role="status" aria-live="polite"></div>
    <canvas width="620" height="508" aria-label="Cabinet and visitor positions"></canvas>
    <form><input aria-label="X" type="text" inputmode="text" autocomplete="off" spellcheck="false" required>.<input aria-label="Y" type="text" inputmode="text" autocomplete="off" spellcheck="false" required>.
    <button type="button" aria-label="Bookmark">☆</button><button type="button">Copy</button><button>Go</button></form>
    <aside hidden>Great distance. <button>OK</button><button>Cancel</button></aside>
    <input type="search" aria-label="Find" placeholder="Search">
    <nav></nav></section>`
    const q=sel=>panel.querySelector('.freight '+sel)
    const status=q('div'),screen=q('canvas'),form=q('form'),ask=q('aside'),search=q('[type=search]'),list=q('nav')
    const [X,Y,mark,copy]=form.elements
    const c=screen.getContext('2d')
    screen.hidden=!full
    form.hidden=mode==='quick'
    const allowed=p=>p && (full || (back?confirmed[key(p)]:prefs.marks[key(p)]&&prefs.visited[key(p)]))
    let chosen=s, hits=[], focused='', pages=16
    function choose(p,text,focus='') {
      chosen=p
      focused=focus
      X.value=p.x
      Y.value=p.y
      status.textContent=text
      mark.textContent=prefs.marks[key(p)]?'★':'☆'
      ask.hidden=true
      paint()
    }
    function paint() {
      hits=[]
      box(c,0,0,620,508,'#042216')
      if(!full) return
      const seen=remote(), live=activity(seen)
      function point(o){return [310+(o.x-chosen.x*W)*.33,254+(o.y+chosen.y*H)*.33]}
      for(let i=-1;i<=1;i++) for(let j=-1;j<=1;j++) {
        const p={x:chosen.x+i,y:chosen.y+j}
        if(p.x<0||p.y<0||p.x>MAX||p.y>MAX) continue
        const x=310+i*W*.33,y=254-j*H*.33
        c.strokeStyle='#205736'
        c.strokeRect(x-W*.165,y-H*.165,W*.33,H*.33)
        for(const o of get(p)) {
          const [u,v]=point(o)
          if(o.kind==='iris'){
            oval(c,u,v,9,9,'#6dffad')
            oval(c,u,v,6,6,'#063d25')
            lettering(c,o.label,x,y+35,18,'#95ffbd')
          } else if(o.game){
            const lit=live(o)||o.game.id===focused
            box(c,u-7,v-7,14,14,lit?'#ffca55':'#438960')
            if(lit) lettering(c,o.label,u,v+(o.slot%12<6?-17:28),17,'#ffe6a0',132)
          } else if(o.kind==='tube') box(c,u-9,v-9,18,18,'#afffcc')
          else continue
          hits.push({u,v,p,title:o.label,focus:o.game?.id})
        }
      }
      for(const person of [...seen,{...player,name:player.name||'◆'}]){
        const [u,v]=point(person)
        if(u<0||u>620||v<0||v>508) continue
        if(api.avatar){
          c.save()
          c.translate(u,v+5)
          c.scale(.6,.6)
          api.avatar(c,{...person,x:0,y:0,moving:false,jump:0})
          c.restore()
        } else {
          const ink=person.color||'#b8ffd6'
          oval(c,u,v,10,7,ink)
          oval(c,u,v-12,8,8,ink)
          for(const dx of [-4,3]) box(c,u+dx,v-14,2,4,'#10291e')
        }
        lettering(c,api.contacts?.label(person,true)??person.name,u,v-34,18,'#cbffcd',120)
        hits.push({u,v,p:cell(person.x,person.y),title:api.contacts?.label(person)??person.name})
      }
      for(let y=0;y<508;y+=6) box(c,0,y,620,2,'#0002')
    }
    screen.onclick=e=>{
      if(!full)return
      const r=screen.getBoundingClientRect()
      const x=(e.clientX-r.left)*620/r.width,y=(e.clientY-r.top)*508/r.height
      const d=h=>Math.hypot(h.u-x,h.v-y)
      const hit=hits.sort((a,b)=>d(a)-d(b))[0]
      if(hit&&d(hit)<28) choose(hit.p,hit.title,hit.focus)
    }
    function button(title,fn) {
      const b=document.createElement('button')
      b.textContent=title
      b.onclick=fn
      list.append(b)
    }
    function refresh() {
      list.replaceChildren()
      const needle=search.value.trim().toLowerCase()
      let n=0
      function row(p,title,focus) {
        if(!allowed(p))return
        const label=(mode==='quick'?'Go  ':'')+title+'  '+dot(p)
        if(label.toLowerCase().includes(needle)&&n++<pages) button(label,()=>mode==='quick'?begin(o,p):choose(p,title,focus))
      }
      for(const p of Object.values(back?confirmed:prefs.marks)) row(p,back?'↩':'★')
      if(full){
        for(const u of remote()) {
          const here=cell(u.x,u.y)
          const visitor=api.contacts?.label(u)??u.name
          row(here,'● '+visitor)
          const id=u.game?.id??u.game
          if(!id) continue
          const machine=get(here).find(o=>o.game?.id===id&&dist(o,u)<115)
          if(machine)row(here,'▣ '+machine.label+' · '+visitor,id)
        }
        for(let i=0;i<catalogue.length&&n<=pages;i++){
          const g=catalogue[i]
          row(directory(i),g.title,g.id)
        }
      }
      if(n>pages) button('…',()=>{ pages+=16;refresh() })
    }
    mark.hidden=!full
    mark.onclick=()=>{
      const p=address(X.value,Y.value)
      if(!p){status.textContent='NOT FOUND';return}
      if(prefs.marks[key(p)]) delete prefs.marks[key(p)]
      else prefs.marks[key(p)]=p
      save();choose(p,dot(p));refresh()
    }
    copy.onclick=async()=>{
      const p=address(X.value,Y.value)
      if(!p){status.textContent='NOT FOUND';return}
      try { await navigator.clipboard.writeText(key(p)); status.textContent='COPIED' }
      catch { status.textContent=key(p) }
    }
    form.oninput=()=>{ask.hidden=true}
    form.onsubmit=e=>{
      e.preventDefault()
      let regFailed=false
      try{registered()}catch{regFailed=true}
      const p=address(X.value,Y.value)
      if(!allowed(p)) {status.textContent='NOT FOUND';return}
      if(!api.online()||(back&&regFailed)){status.textContent='MAINTENANCE';return}
      if(full&&Math.max(p.x,p.y)>100){
        let remote=null,freightFailed=false
        try{remote=api.freight?.()??null}catch{freightFailed=true}
        if((regFailed||freightFailed)&&!prefs.warned){
          status.textContent='MAINTENANCE'
          return
        }
        if(remote&&!remote.warned){
          let ok
          try{ok=api.registerStation(s,p)}catch{ok=false}
          if(ok===false){
            status.textContent='MAINTENANCE'
            return
          }
        }
        if(!prefs.warned&&!remote?.warned) {
          prefs.warned=true;save();ask.hidden=false
          ask.children[0].onclick=()=>begin(o,p)
          ask.children[1].onclick=()=>{ask.hidden=true}
          return
        }
        if(remote?.warned&&!prefs.warned){prefs.warned=true;save()}
        api.say('Alrighty')
      }
      begin(o,p)
    }
    search.oninput=()=>{pages=16;refresh()}
    refresh()
    choose(s,message)
    if(full) {
      let hasFreight=false
      try{hasFreight=!!api.freight?.()}catch{hasFreight=false}
      if(hasFreight) {
        let closed=false
        api.onClose(()=>{closed=true})
        api.registerStation(s,undefined,receipt=>{
          if(closed)return
          try{registered()}catch{status.textContent='MAINTENANCE';return}
          if(receipt.error){status.textContent=receipt.error;return}
          if(status.textContent===message)status.textContent=receipt.greeting
        })
      }
      const timer=setInterval(paint,500)
      api.onClose(()=>clearInterval(timer))
    }
  }
  function act(o) {
    if(trip||!o?.station)return false
    if(o.kind==='cabinet'){api.launch(o.game);return true}
    if(o.kind==='terminal'){map(o,'map');return true}
    if(!['tube','iris'].includes(o.kind))return false
    if(!api.online()){api.say('Maintenance');return true}
    const confirmed=registered()
    if(o.kind==='iris') {
      if(dist(o,player)>34){api.say('Stand on the circle');return true}
      if(Object.keys(confirmed).length) map(o,'return')
      return true
    }
    if(Object.keys(prefs.entries).length){
      const quick=Object.keys(confirmed).length&&Object.values(prefs.marks).some(p=>prefs.visited[key(p)])
      map(o,quick?'quick':'map')
    } else {
      const now=performance.now()
      taps=now-last<650?taps+1:1
      last=now
      if(taps>=3){taps=0;map(o,'map')}
    }
    return true
  }
  function cancel(reset=true) {
    if(!trip)return
    if(reset) Object.assign(player,trip.start)
    signal('cancel')
    trip=null
  }
  function visit(p){
    if(!prefs.visited[key(p)]) {prefs.visited[key(p)]=true;save()}
  }
  function step(dt,input={}) {
    time+=dt
    const r=trip
    if(!r){
      if(player.y<=220) {
        const p=cell(player.x,player.y)
        if(!prefs.visited[key(p)]&&Math.hypot(player.x-p.x*W+(entry(p)?112:0),player.y+p.y*H)<34 && address(p.x,p.y)) visit(p)
      }
      return false
    }
    if(!api.online()){cancel();api.say('Maintenance');return true}
    if(r.path.length) {
      const a=r.path[0],d=dist(a,player),scale=Math.min(1,dt*220/Math.max(.01,d))
      const dx=a.x-player.x,dy=a.y-player.y,ix=input.x||0,iy=input.y||0
      if(Math.hypot(ix,iy)>.3){
        r.opposed=(dx*ix+dy*iy<d*.35)?r.opposed+dt:0
        if(r.prev&&r.prev.x*ix+r.prev.y*iy<-.12) r.changes++
        r.prev={x:ix,y:iy}
        if(r.opposed>=.16 || r.changes>=2){cancel(false);return false}
      } else r.opposed=0
      player.x+=dx*scale
      player.y+=dy*scale
      if(d<=dt*220+.01) r.path.shift()
      if(!r.path.length){r.t=0;api.sound('tube')}
      return true
    }
    const before=r.t, t=r.t+=dt, {from,to}=r
    Object.assign(player,flight(from,to,t,r.still))
    if(t>=3.6&&before<3.6) api.sound('click')
    if(t>=5.1) {
      player.x=to.x;player.y=to.y
      if(to.kind==='iris')visit(to.station)
      signal('finish')
      trip=null
    }
    return true
  }
  function drawRide(c,drawPlayer,ride=trip,subject=player) {
    if(!ride||!Number.isFinite(ride.t)||!ride.from||!ride.to)return
    if(!Number.isFinite(subject?.x)||!Number.isFinite(subject?.y))return
    const {t,from,to}=ride
    if(ride.still) {
      drawPlayer(c,subject.x,subject.y)
      return
    }
    const direction=Math.sign(to.x-from.x)||1
    c.save()
    c.translate(subject.x,subject.y)
    if(t>1.2&&t<2.85) {
      box(c,-1500,-65,3000,76,'#7dcbe255')
      for(const y of [-66,10]) box(c,-1500,y,3000,5,'#bbdaea')
      for(let i=-7;i<8;i++){
        const x=i*190-direction*(t*970%190)
        box(c,x,-66,8,80,'#435465')
        box(c,x+9,-60,136,3,'#e7fffe')
      }
    }
    if(t>3.39&&t<4.1){
      // Subterranean strata + pipe cutaway and progressive iris glow; never call drawPlayer here.
      const progress=clamp((t-3.39)/0.71)
      box(c,-96,-34,192,68,'#131d24d8')
      box(c,-92,-24,184,12,'#26343d')
      box(c,-92,-12,184,14,'#1c2730')
      box(c,-92,2,184,18,'#10171d')
      box(c,-86,-10,172,12,'#34515c')
      box(c,-86,-8,172,8,'#0a1d24')
      oval(c,-direction*70*(1-progress),-4,8,4,'#7bf8c0a8')
      oval(c,0,-3,15+progress*12,9+progress*6,'#94ffd644')
      oval(c,0,-3,5+progress*10,3+progress*6,'#94ffdacc')
    } else {
      const squash=smooth(t/.28)*(1-smooth((t-.55)/.55))
      const rise=smooth((t-4.1)/.85)
      if(t>3.05){
        c.beginPath()
        c.rect(-64,-126,128,133)
        c.clip()
        c.translate(0,(1-rise)*78)
      }
      c.translate(0,-24)
      c.rotate(direction*Math.PI/2*(smooth((t-.96)/.45)+smooth((t-2.62)/.45))*(t<3.4?1:0))
      const scale=smooshScale(subject?.scaleClass,squash)
      c.scale(scale.x,scale.y)
      drawPlayer(c,0,24)
    }
    c.restore()
  }
  function drawRemote(c,subject,avatar) {
    drawRide(c,(ctx,x,y)=>avatar(ctx,{...subject,x,y}),subject.ride,subject)
  }
  return {objects,draw,act,step,riding:()=>!!trip,drawRide,drawRemote,cancel}
}
