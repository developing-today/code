// Local route planning only. The ordinary movement controller remains the sole
// writer of feet positions, so a tap has the same speed and collisions as a pad.
import {gap} from './play.mjs'

const cell=16, margin=384, reach=2304, last=2147483647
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
    if(dx>o.w/2+4||dy>o.h/2+4||dy< -o.h/2-(height[o.kind]??25))continue
    const d=gap(pos,o)+distance(pos,o)*.001
    if(d<score){best=o;score=d}
  }
  return best
}

// Collect only tiles in the search window. Even a trip to the final grid
// coordinate uses local offsets and a bounded number of warehouse queries.
function scene(api,tube,p,q){
  const left=Math.min(p.x,q.x)-margin, right=Math.max(p.x,q.x)+margin
  const top=Math.min(p.y,q.y)-margin, bottom=Math.max(p.y,q.y)+margin
  const objects=bottom>=220?[...api.objects]:[]
  if(top<220){
    for(let i=Math.max(0,Math.round(left/1088));i<=Math.min(last,Math.round(right/1088));i++)
      for(let j=Math.max(0,Math.round(-bottom/896));j<=Math.min(last,Math.round(-top/896));j++)
        objects.push(...tube.objects(1088*i,-896*j))
  }
  return objects
}

// Bounds mirror play.mjs. The room envelope has a real opening at x=0.
// Shutters reserve the entire closed area, including the two threshold sides.
function available(api,p){
  if(p.y<220)return p.x>=-524&&p.x<=1088*last&&p.y>=-896*last&&(p.y<=195||Math.abs(p.x)<=49)
  if(p.x< -1440||p.x>3052||p.y>5316)return false
  if(p.x<=-60&&p.y<=1852&&api.read('arcade',false))return false
  if(p.x>=1888&&p.y<=1312&&api.read('den',false))return false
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
function clear(a,b,solids){
  for(const y of [195,220]){
    if((a.y<y)!==(b.y<y)&&Math.abs(a.x+(b.x-a.x)*(y-a.y)/(b.y-a.y))>48)return false
  }
  for(const o of solids)if(crosses(a,b,o,12)){
    // A player may already be touching a chair or a newly closed gate.
    if(gap(a,o)<=12&&gap(b,o)>12&&!crosses(a,b,o,9))continue
    return false
  }
  return true
}
function usable(p,o,objects){
  if(o.kind==='iris'||o.kind==='tube')return distance(p,o)<=24
  if(gap(p,o)>42)return false
  // Do not open a machine behind another one or use a fixture through a wall.
  return !objects.some(other=>other!==o&&other.solid&&crosses(p,o,other,0))
}

// A* on a local grid anchored at the player's exact feet. Rasterise solids
// once per tap, not once per node or animation frame. No corner squeezing.
function find(api,p,q,target,objects){
  const solids=objects.filter(o=>o.solid)
  if(target&&usable(p,target,objects))return []
  if(!available(api,q))return null
  if(!target&&clear(p,q,solids))return [q]
  const cols=Math.ceil((Math.abs(q.x-p.x)+2*margin)/cell)+1
  const rows=Math.ceil((Math.abs(q.y-p.y)+2*margin)/cell)+1
  const col=Math.ceil((Math.max(0,p.x-q.x)+margin)/cell)
  const row=Math.ceil((Math.max(0,p.y-q.y)+margin)/cell)
  const x0=p.x-col*cell,y0=p.y-row*cell, start=row*cols+col
  const n=cols*rows,closed=new Uint8Array(n),cost=new Float64Array(n).fill(Infinity),via=new Int32Array(n)
  for(const o of solids){
    const l=Math.max(0,Math.ceil((o.x-o.w/2-12-x0)/cell)),r=Math.min(cols-1,Math.floor((o.x+o.w/2+12-x0)/cell))
    const t=Math.max(0,Math.ceil((o.y-o.h/2-12-y0)/cell)),b=Math.min(rows-1,Math.floor((o.y+o.h/2+12-y0)/cell))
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
    if(target?usable(here,target,objects):distance(here,q)<cell&&clear(here,q,solids)){
      const path=[]
      for(let j=i;j!==start;j=via[j])path.push(point(j))
      path.reverse()
      if(!target)path.push(q)
      // Pull straight lines within each short run of waypoints. Keeping the
      // lookahead bounded avoids quadratic work in a crowded warehouse.
      const result=[]
      for(let a=0;a<path.length;){
        let b=Math.min(a+12,path.length-1)
        while(b>a&&!clear(result.at(-1)??p,path[b],solids))b--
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
      push(j,g+distance(next,q))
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
    route=null
    api.log?.('input',{action:'walk',phase:'arrive',kind:target?.kind})
    if(target){
      if(!usable(p,target,objects))return fail()
      interact(target)
    }
    return true
  }
  function go(pos){
    cancel()
    if(!finite(pos)||!finite(p)||tube.riding()||api.validating?.())return false
    if(distance(p,pos)>reach)return fail()
    const q={x:pos.x,y:pos.y},objects=scene(api,tube,p,q)
    const target=hit(q,objects),dest=target?{x:target.x,y:target.y}:q
    const path=find(api,p,dest,target,objects)
    if(!path)return fail()
    route={target,game:target?.game?.id,objects,dest,path,index:0,last:Infinity,stall:0,elapsed:0,retried:false}
    // Journal positions belong to actual feet. Put the requested offset in
    // dx/dy so replay never appears to jump straight to the destination.
    api.log?.('input',{action:'walk',phase:'start',dx:q.x-p.x,dy:q.y-p.y,kind:target?.kind})
    return path.length?true:finish()
  }
  function steer(dt,input){
    if(!route)return input
    if(input.x||input.y||tube.riding()||api.validating?.()||p.emote==='fall'){
      cancel();return input
    }
    const r=route
    r.elapsed+=dt
    if(r.elapsed>30||r.game!==r.target?.game?.id){fail();return input}
    const speed=dt*(input.fast?278:155)
    const tolerance=Math.max(1,(p.drunk||0)*speed*.36)
    while(r.index<r.path.length&&distance(p,r.path[r.index])<=tolerance){
      r.index++;r.last=Infinity;r.stall=0
    }
    if(r.index===r.path.length){finish();return input}
    const next=r.path[r.index],d=distance(p,next)
    r.stall=d>=r.last-.01?r.stall+dt:0
    r.last=d
    if(r.stall>.32||!available(api,next)){
      if(r.retried){fail();return input}
      r.path=find(api,p,r.dest,r.target,r.objects)
      if(!r.path){fail();return input}
      r.index=0;r.retried=true;r.stall=0;r.last=Infinity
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
