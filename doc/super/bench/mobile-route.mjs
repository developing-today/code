// Run from the repository root on Fleet with Node 24.
// This measures synchronous planning, excluding painting, transport and walking.
import assert from 'node:assert/strict'
import {cpus} from 'node:os'
import {floor,spawn} from '../../../pkgs/id-explorer/super/floor.mjs'
import {catalog} from '../../../pkgs/id-explorer/super/play.mjs'
import {warehouse} from '../../../pkgs/id-explorer/super/tube.mjs'
import {clickWalk} from '../../../pkgs/id-explorer/super/walk.mjs'
import {cameraFrame} from '../../../pkgs/id-explorer/super/camera.mjs'

const player={...spawn}
const api={player,catalog:catalog([]),read:(_,fallback)=>fallback,local:(_,fallback)=>fallback,
  say:message=>assert.fail(message),sound(){}}
const hotel=floor(api)
Object.assign(api,hotel)
const walk=clickWalk(api,warehouse(api),()=>assert.fail('unexpected immediate action'))
const cabinet=api.objects.find(o=>o.kind==='cabinet'&&o.game.id==='rally')
const view={W:390,H:844,dpr:2,dt:1/60,insets:{top:120,bottom:164}}
let camera
function measure(name,task,batch=1){
  const times=[]
  for(let i=0;i<280;i++){
    const start=performance.now()
    for(let j=0;j<batch;j++)task(i*batch+j)
    if(i>=30)times.push((performance.now()-start)/batch)
  }
  times.sort((a,b)=>a-b)
  const pct=p=>+times[Math.ceil(times.length*p)-1].toFixed(5)
  console.log(JSON.stringify({name,batch,n:times.length,unit:'ms',p50:pct(.5),p95:pct(.95),p99:pct(.99),max:pct(1)}))
}
console.log(process.version,cpus()[0]?.model)
for(const [name,goal] of [
  ['floor',{x:-725,y:3050}],['desk detour',{x:-700,y:2310}],
  ['arcade',{x:cabinet.x,y:cabinet.y-50}]
])measure(name,()=>{
  assert.ok(walk.go(goal))
  assert.ok(walk.active())
  walk.cancel()
})
measure('camera',i=>{
  player.x=spawn.x+Math.sin(i/100)*240
  camera=cameraFrame(camera,player,hotel,view)
},100)
assert.ok(Number.isFinite(camera.cy))
