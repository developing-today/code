// Local route planning only. The ordinary movement controller remains the sole
// writer of feet positions, so a tap has the same speed and collisions as a pad.
import {gap,avatarRadiusPx,canSitFrom} from './play.mjs'
import {WAREHOUSE_W,WAREHOUSE_H,WAREHOUSE_HALF_W} from './tube.mjs'

const cell=16, margin=384, reach=23040, onlineReach=230400, last=2147483647
const distance=(a,b)=>Math.hypot(a.x-b.x,a.y-b.y)
const finite=p=>Number.isFinite(p?.x)&&Number.isFinite(p?.y)
const height={cabinet:57,chair:20,desk:42,bar:42,shop:42,fridge:90,tube:105,terminal:67,iris:0,gate:0,button:5}

// A cabinet's screen and a map's display sit above their collision footprint.
// Prefer an exact footprint in a tie and never treat blank floor as an action.
function hit(pos,objects){
  let best,score=Infinity
  for(const o of objects){
    if(!o.label||o.kind==='wall')continue
    const dx=Math.abs(pos.x-o.x),dy=pos.y-o.y
    const w=o.topW??o.w,h=o.topH??o.h
    if(dx>w/2+4||dy>h/2+4||dy< -h/2-(height[o.kind]??25))continue
    const d=gap(pos,o)+distance(pos,o)*.001
    if(d<score){best=o;score=d}
  }
  return best
}

// Route between the actual openings on the fixed north floor. Each edge
// joins adjacent regions. The local search still has to reach the opening,
// so a shutter, a pitch rail or new furniture cannot be bypassed.
const doors=[
  ['warehouse','back',0,220],
  ['back','arcade',-72,1310],
  ['arcade','atrium',-764,1840],
  ['atrium','hall',928,2260],
  ['reception','atrium',280,2640],
  ['reception','hall',928,3280],
  ['bar','hall',928,3792],
  ['den','north',1956,1300],
  ['north','hall',1540,2240],
  ['south','hall',2010,3792],
  ['south','bar',928,4350],
]
function zone(p){
  if(p.y<220)return 'warehouse'
  if(p.x<840){
    if(p.y<1840)return p.x< -72?'arcade':'back'
    if(p.y<2640)return 'atrium'
    return p.y<3792?'reception':'bar'
  }
  if(p.y<1300&&p.x>=840)return 'den'
  if(p.y<2240)return 'north'
  return p.y<3792?'hall':'south'
}
function crossings(from,to){
  if(from===to)return []
  const seen=new Set([from]),queue=[{name:from,path:[]}]
  for(const {name,path} of queue)for(const [a,b,x,y] of doors){
    if(a!==name&&b!==name)continue
    const other=name===a?b:a
    if(seen.has(other))continue
    const next=path.concat({x,y})
    if(other===to)return next
    queue.push({name:other,path:next})
    seen.add(other)
  }
  return null
}

// Tube districts have a north/south aisle through x=0 and an east/west
// aisle 112 px north of each intersection. At the final northern edge use
// the southern lane. These are just coordinates, never extra tile loads.
function* lanes(p,q){
  const x=Math.round(p.x/WAREHOUSE_W)*WAREHOUSE_W,u=Math.round(q.x/WAREHOUSE_W)*WAREHOUSE_W
  const row=Math.round(-q.y/WAREHOUSE_H)
  const y=-row*WAREHOUSE_H+(row===last?112:-112)
  yield {x,y:p.y}
  let at=p.y
  while(Math.abs(y-at)>WAREHOUSE_H){
    at+=Math.sign(y-at)*WAREHOUSE_H
    yield {x,y:at}
  }
  yield {x,y}
  for(let i=x;i!==u;){
    i+=Math.sign(u-i)*WAREHOUSE_W
    yield {x:i,y}
  }
}
function* itinerary(p,q){
  const from=zone(p),to=zone(q)
  const via=crossings(from,to)
  if(!via)return
  // Keep one warehouse turn in memory, regardless of the number of districts.
  function* turns(){
    if(from==='warehouse')yield* lanes(p,via[0]??q)
    yield* via
    if(from!=='warehouse'&&to==='warehouse')yield* lanes(via.at(-1),q)
  }
  let prev=p
  for(const point of turns()){
    if(distance(prev,point)>1)yield point
    prev=point
  }
  // Preserve the exact target object so arrival uses its interaction rules.
  yield q
}
const gate=o=>o.kind==='shutter'||o.kind==='gate'||o.kind==='rail'
const sameGame=(o,r)=>o?.game?.id===r.game&&o?.game?.seed===r.seed&&o?.game?.launch===r.launch

// Collect only tiles in the search window. Even a trip to the final grid
// coordinate uses local offsets and a bounded number of warehouse queries.
function scene(api,tube,p,q){
  const left=Math.min(p.x,q.x)-margin, right=Math.max(p.x,q.x)+margin
  const top=Math.min(p.y,q.y)-margin, bottom=Math.max(p.y,q.y)+margin
  const objects=bottom>=220?[...api.objects]:[]
  if(top<220){
    for(let i=Math.max(0,Math.round(left/WAREHOUSE_W));i<=Math.min(last,Math.round(right/WAREHOUSE_W));i++)
      for(let j=Math.max(0,Math.round(-bottom/WAREHOUSE_H));j<=Math.min(last,Math.round(-top/WAREHOUSE_H));j++)
        objects.push(...tube.objects(WAREHOUSE_W*i,-WAREHOUSE_H*j))
  }
  return objects
}

// Bounds mirror play.mjs. The room envelope has a real opening at x=0.
// Shutters reserve the entire closed area, including the two threshold sides.
function isBackroomInterior(p){
  return p.x>-72&&p.x<840&&p.y>=220&&p.y<1840
}
function isHiddenBackroom(api,p,q){
  if(!(p.y>=220&&!isBackroomInterior(p)&&isBackroomInterior(q)))return false
  // Allow stepping directly through the open breakroom service doorway from Arcade.
  if(api?.read?.('breakroom',false)===false&&p.x>=-240&&p.x<=-72&&Math.abs(p.y-1310)<=90&&q.x>-72&&q.x<=20&&Math.abs(q.y-1310)<=90)
    return false
  return true
}
function available(api,p){
  if(p.y<220)return p.x>=-WAREHOUSE_HALF_W+20&&p.x<=WAREHOUSE_W*last&&p.y>=-WAREHOUSE_H*last&&(p.y<=195||Math.abs(p.x)<=49)
  if(p.x< -1440||p.x>3052||p.y>5316)return false
  if(p.x<=-60&&p.y<=1852&&api.read('arcade',false))return false
  if(p.x>=828&&p.y<=1312&&api.read('den',false))return false
  return true
}

// Test a swept segment against the padded footprint, including both ends.
// No division by near-zero slopes for parallel travel along a wall.
function crosses(a,b,o,pad){
  let low=0,high=1
  for(const axis of ['x','y']){
    const delta=b[axis]-a[axis],offset=o[axis]-a[axis],r=(axis==='x'?o.w:o.h)/2+pad
    if(!delta){if(Math.abs(offset)>r)return false;continue}
    const u=(offset-r)/delta,v=(offset+r)/delta
    low=Math.max(low,Math.min(u,v));high=Math.min(high,Math.max(u,v))
    if(low>high)return false
  }
  return true
}
function clear(a,b,solids,pad){
  for(const y of [195,220]){
    if((a.y<y)!==(b.y<y)&&Math.abs(a.x+(b.x-a.x)*(y-a.y)/(b.y-a.y))>48)return false
  }
  for(const o of solids)if(crosses(a,b,o,pad)){
    // A player may already be touching a chair or a newly closed gate.
    if(gap(a,o)<=pad&&gap(b,o)>pad&&!crosses(a,b,o,pad-3))continue
    return false
  }
  return true
}
function usable(p,o,objects){
  if(o.kind==='iris'||o.kind==='tube')return distance(p,o)<=24
  if(gap(p,o)>42)return false
  if(o.kind==='chair'&&!canSitFrom(p,o))return false
  // Do not open a machine behind another one or use a fixture through a wall.
  return !objects.some(other=>other!==o&&other.solid&&crosses(p,o,other,0))
}

// A* on a local grid anchored at the player's exact feet. Rasterise solids
// once per tap, not once per node or animation frame. No corner squeezing.
function find(api,p,q,target,objects){
  const pad=Math.ceil(avatarRadiusPx(p.scaleClass))+2
  const solids=objects.filter(o=>o.solid)
  if(target&&usable(p,target,objects))return []
  if(!available(api,q))return null
  if(!target&&clear(p,q,solids,pad))return [q]
  const cols=Math.ceil((Math.abs(q.x-p.x)+2*margin)/cell)+1
  const rows=Math.ceil((Math.abs(q.y-p.y)+2*margin)/cell)+1
  const col=Math.ceil((Math.max(0,p.x-q.x)+margin)/cell)
  const row=Math.ceil((Math.max(0,p.y-q.y)+margin)/cell)
  const x0=p.x-col*cell,y0=p.y-row*cell, start=row*cols+col
  const n=cols*rows
  if(n>65536)return null
  const closed=new Uint8Array(n),cost=new Float64Array(n).fill(Infinity),via=new Int32Array(n)
  for(const o of solids){
    const l=Math.max(0,Math.ceil((o.x-o.w/2-pad-x0)/cell)),r=Math.min(cols-1,Math.floor((o.x+o.w/2+pad-x0)/cell))
    const t=Math.max(0,Math.ceil((o.y-o.h/2-pad-y0)/cell)),b=Math.min(rows-1,Math.floor((o.y+o.h/2+pad-y0)/cell))
    if(l<=r)for(let y=t;y<=b;y++)closed.fill(1,y*cols+l,y*cols+r+1)
  }
  const heap=[],point=i=>({x:x0+i%cols*cell,y:y0+Math.floor(i/cols)*cell})
  function push(id,priority){
    let j=heap.length
    while(j){
      const parent=(j-1)>>1
      if(heap[parent].priority<=priority)break
      heap[j]=heap[parent];j=parent
    }
    heap[j]={id,priority}
  }
  function pop(){
    const {id}=heap[0],tail=heap.pop()
    if(heap.length){
      let i=0
      while(i*2+1<heap.length){
        let j=i*2+1
        if(j+1<heap.length&&heap[j+1].priority<heap[j].priority)j++
        if(heap[j].priority>=tail.priority)break
        heap[i]=heap[j];i=j
      }
      heap[i]=tail
    }
    return id
  }
  closed[start]=0;cost[start]=0;push(start,0)
  while(heap.length){
    const i=pop()
    if(closed[i])continue
    closed[i]=2
    const here=point(i)
    if(target?usable(here,target,objects):distance(here,q)<cell&&clear(here,q,solids,pad)){
      const path=[]
      for(let j=i;j!==start;j=via[j])path.push(point(j))
      path.reverse()
      if(!target)path.push(q)
      // Pull straight lines within each short run of waypoints. Keeping the
      // lookahead bounded avoids quadratic work in a crowded warehouse.
      const result=[]
      for(let a=0;a<path.length;){
        let b=Math.min(a+12,path.length-1)
        while(b>a&&!clear(result.at(-1)??p,path[b],solids,pad))b--
        result.push(path[b]);a=b+1
      }
      return result
    }
    for(let y=-1;y<=1;y++)for(let x=-1;x<=1;x++){
      if(!x&&!y||i%cols+x<0||i%cols+x>=cols)continue
      const j=i+y*cols+x
      if(j<0||j>=n||closed[j])continue
      if(x&&y&&(closed[i+x]===1||closed[i+y*cols]===1))continue
      const g=cost[i]+(x&&y?Math.SQRT2:1)*cell
      if(g>=cost[j])continue
      const next=point(j)
      if(!available(api,next)){closed[j]=1;continue}
      cost[j]=g;via[j]=i
      // With eight movement directions, octile distance avoids exploring
      // wide bands of near-ties along a long diagonal approach.
      const dx=Math.abs(next.x-q.x),dy=Math.abs(next.y-q.y)
      push(j,g+Math.max(dx,dy)+(Math.SQRT2-1)*Math.min(dx,dy))
    }
  }
  return null
}

export function clickWalk(api,tube,interact){
  const p=api.player
  let route=null
  function cancel(){
    if(route)api.log?.('input',{action:'walk',phase:'cancel'})
    route=null
  }
  function fail(){
    cancel()
    api.say('No clear path. Try a closer spot.')
    return false
  }
  function finish(){
    const {target,objects}=route
    if(target&&!usable(p,target,objects))return fail()
    route=null
    api.log?.('input',{action:'walk',phase:'arrive',kind:target?.kind})
    if(target)interact(target)
    return true
  }
  function leg(r){
    const q=r.point,final=q===r.dest
    // Never size a grid using a stale waypoint after server correction.
    if(distance(p,q)>4096)return false
    const objects=scene(api,tube,p,q)
    if(final&&r.target){
      // A distant tile may have fallen out of the warehouse cache.
      const selected=hit(r.tap,objects)
      if(!selected||selected.kind!==r.target.kind||selected.x!==q.x||selected.y!==q.y||
          !sameGame(selected,r))return false
      r.target=selected
    }
    const path=find(api,p,q,final?r.target:null,objects)
    if(!path)return false
    const gates=objects.filter(gate)
    Object.assign(r,{objects,path,gates,solid:gates.map(o=>o.solid),
      index:0,last:Infinity,stall:0})
    return true
  }
  function advance(r){
    r.point=r.via.next().value
    return !!r.point&&leg(r)
  }
  function go(pos){
    cancel()
    if(!finite(pos)||!finite(p)||tube.riding()||api.validating?.())return false
    const length=distance(p,pos),extended=length>reach
    if(length>onlineReach||!available(api,p))return fail()
    if(extended&&!api.online?.())return fail()
    const tap={x:pos.x,y:pos.y}
    const outsideBackroom=p.y>=220&&!isBackroomInterior(p)
    const tapList=tap.y<220?tube.objects(tap.x,tap.y):(outsideBackroom?api.objects.filter(o=>!o.backroomOnly):api.objects)
    const target=hit(tap,tapList)
    const dest=target?{x:target.x,y:target.y}:tap
    if(isHiddenBackroom(api,p,dest)||!available(api,dest))return fail()
    const d=distance(p,dest),local=d<=1152
    const r={target,game:target?.game?.id,seed:target?.game?.seed,launch:target?.game?.launch,
      tap,dest,extended,elapsed:0,retried:false}
    const start={x:p.x,y:p.y}
    r.via=local?[dest].values():itinerary(start,dest)
    if(!advance(r)){
      // Try the ordinary short path first, even across room lines. A fridge
      // just behind a wall should not trigger a tour of the entire hotel.
      if(!local||d<=128||zone(p)===zone(dest))return fail()
      r.via=itinerary(start,dest)
      if(!advance(r))return fail()
    }
    route=r
    // Journal positions belong to actual feet. Put the requested offset in
    // dx/dy so replay never appears to jump straight to the destination.
    api.log?.('input',{action:'walk',phase:'start',dx:tap.x-p.x,dy:tap.y-p.y,kind:target?.kind})
    return (r.path.length||r.point!==r.dest)?true:finish()
  }
  function steer(dt,input){
    if(!route)return input
    if(input.x||input.y||tube.riding()||api.validating?.()||p.emote==='fall'){
      cancel();return input
    }
    const r=route
    // A long automatic walk must not exhaust the bounded offline trace.
    if(r.extended&&!api.online?.()){
      cancel()
      api.say('Long walk stopped. Choose a destination when back online.')
      return input
    }
    r.elapsed+=dt
    if(r.elapsed>30||!sameGame(r.target,r)||
       (r.target&&!r.target.station&&!api.objects.includes(r.target))){fail();return input}
    // A closing gate invalidates a cached straight line *before* another
    // movement step. A change in the next section is read when it starts.
    if(r.gates.some((o,i)=>o.solid!==r.solid[i])){
      if(!leg(r))fail()
      return input
    }
    const speed=dt*(input.fast?278:155)
    const tolerance=Math.max(1,(p.drunk||0)*speed*.36)
    while(r.index<r.path.length&&distance(p,r.path[r.index])<=tolerance){
      r.index++;r.last=Infinity;r.stall=0
    }
    if(r.index===r.path.length){
      if(r.point===r.dest)finish()
      else {
        r.elapsed=0;r.retried=false
        if(!advance(r))fail()
      }
      return input
    }
    const next=r.path[r.index],d=distance(p,next)
    r.stall=d>=r.last-.01?r.stall+dt:0
    r.last=d
    if(r.stall>.32||!available(api,next)){
      if(r.retried||!leg(r)){fail();return input}
      r.retried=true
      return input
    }
    // Scale down the last step instead of warping or overshooting the target.
    const scale=Math.max(d,speed)
    return {...input,x:(next.x-p.x)/scale,y:(next.y-p.y)/scale}
  }
  function draw(ctx){
    if(!route)return
    const {path,index,target}=route
    ctx.save()
    ctx.lineWidth=2;ctx.strokeStyle='#fff5c8cc'
    ctx.setLineDash([3,7]);ctx.beginPath();ctx.moveTo(p.x,p.y)
    for(let i=index;i<path.length;i++)ctx.lineTo(path[i].x,path[i].y)
    ctx.stroke();ctx.setLineDash([])
    const end=path.at(-1)
    if(end){
      ctx.strokeStyle=target?'#ffd07a':'#83ffe0'
      ctx.fillStyle='#10132eaa'
      ctx.beginPath();ctx.ellipse(end.x,end.y,12,7,0,0,Math.PI*2)
      ctx.fill();ctx.stroke()
    }
    ctx.restore()
  }
  return {go,steer,cancel,draw,active:()=>!!route}
}

// Only advertise public fixtures. Discovery of service spaces stays in-world.
export function destinations(api){
  const entries=[]
  for(const kind of ['desk','music','bar','jukebox','shop','cabinet']){
    for(const o of api.objects){
      if(o.kind!==kind)continue
      const machine=kind==='cabinet'
      if(machine&&(!o.game||api.read('arcade',false)))continue
      const deal={game:o.game?.id,seed:o.game?.seed,launch:o.game?.launch}
      entries.push({
        section:machine?'Arcade':'Hotel',
        label:machine?(o.slot+1)+' · '+o.game.title:o.label,
        go(walker){
          if(!api.objects.includes(o)||!sameGame(o,deal)||(machine&&api.read('arcade',false))){
            api.say('The floor has changed. Choose again.')
            return false
          }
          return walker.go(o)
        }
      })
    }
  }
  return entries
}
