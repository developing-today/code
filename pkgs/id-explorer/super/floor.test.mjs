import test from 'node:test'
import assert from 'node:assert/strict'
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
  assert.ok(all('fridge')[0].x>pool.x)
  const clear=(x,y)=>objects.every(o=>!o.solid || Math.abs(o.x-x)>=o.w/2+11 || Math.abs(o.y-y)>=o.h/2+11)
  for(let x=-330;x<440;x++)assert.ok(clear(x,1310))
  for(let y=220;y<=1310;y++)assert.ok(clear(0,y))
  for(let y=1740;y<=2780;y++)assert.ok(clear(-710,y))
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
  assert.equal(grid[idx(2900,370)],0)
  assert.equal(grid[idx(470,620)],0)
  for(const o of objects.filter(o=>o.label)){
    let reached=false
    visit(o.x,o.y,o.w,o.h,38,i=>{if(grid[i]===2)reached=true})
    assert.ok(reached,o.kind+' near '+o.x+','+o.y)
  }
})
