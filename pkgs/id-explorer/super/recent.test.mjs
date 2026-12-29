import {test} from 'node:test'
import assert from 'node:assert/strict'
import {recentScene} from './history.mjs'
test('Time review • snapshots keep only nearby motion and never include account fields, titles or free text',()=>{
  const r=recentScene()
  const p={x:0,y:0,id:'private',avatar:'private',game:'private',name:'private',emote:'private',text:'private',color:'private'}
  const others=[{...p,x:45,emote:'wave'},{...p,y:271},{...p,x:-481}]
  r.capture(0,p,others,true)
  others[0].x=1
  r.capture(50,p,others,true)
  r.capture(200,p,others,false)
  const f=r.read(200)
  assert.equal(f.length,2)
  assert.deepEqual(f.map(x=>x.actors.length),[2,1])
  assert.equal(f[0].actors[1].x,45)
  assert.equal(f[0].actors[1].emote,'wave')
  assert.equal(f[1].offline,true)
  assert.equal(f[0].actors[0].playing,true)
  assert.ok(!JSON.stringify(f).includes('private'))
})
test('Time review • bound burst, stale tab, rewind buffer and clear',()=>{
  const r=recentScene(),p={x:1,y:1},others=Array(128).fill(p)
  for(let t=0;t<90000;t+=200)r.capture(t,p,others,true)
  const f=r.read(90000)
  assert.equal(f[0].at,30000)
  assert.equal(f.length,300)
  assert.equal(f.at(-1).actors.length,96)
  assert.equal(r.read(150001).length,0)
  r.capture(151000,p,[],true)
  r.clear()
  assert.equal(r.read(151000).length,0)
})

// The ring before #27765 stored every frame in full. It is the oracle the
// delta encoding must decode back to, frame for frame.
function fullRing(windowMs){
  const ring=[]
  let last=-Infinity
  const expire=at=>{while(ring.length&&at-ring[0].at>windowMs)ring.shift()}
  return {
    capture(at,actors,online,controls){
      if(at<last+200)return
      last=at
      expire(at)
      ring.push({at,actors,offline:!online,...(controls?{controls}:{})})
    },
    read(at){expire(at);return ring.slice()},
  }
}
function walkers(count,seed){
  let s=seed>>>0
  const rand=()=>(s=(Math.imul(s,1103515245)+12345)>>>0)/4294967296
  return Array.from({length:count},(_,i)=>({x:Math.round(rand()*800-400),y:Math.round(rand()*500-250),color:'#'+(0x100000+i*4099).toString(16).slice(-6),face:1,jump:0,emote:''}))
}
function step(people,seed,t){
  let s=(seed+t)>>>0
  const rand=()=>(s=(Math.imul(s,1103515245)+12345)>>>0)/4294967296
  for(const p of people){
    const r=rand()
    if(r<.3){p.x+=Math.round(rand()*20-10);p.y+=Math.round(rand()*20-10)}
    else if(r<.35)p.emote=['wave','dance','',''][Math.floor(rand()*4)]
    else if(r<.37)p.jump=p.jump?0:12
    else if(r<.39)p.face=-p.face
  }
}
test('Time review • delta frames decode to exactly the full frames over ten minutes of a moving crowd',()=>{
  for(const [count,checkpointEvery] of [[2,25],[20,25],[96,7],[130,1]]){
    const people=walkers(count,count)
    const me={x:0,y:0,color:'#123456',face:1,jump:0,emote:''}
    const scene=recentScene({windowMs:600000,checkpointEvery})
    const oracle=fullRing(600000)
    for(let t=0;t<660000;t+=200){
      step(people,count,t)
      if(t%37000<200)me.x+=40
      const online=t%91000>1000
      scene.capture(t,me,people,online)
      // Normalise the inputs exactly as the scene does for the oracle.
      oracle.capture(t,[me,...(online?people:[])].filter(p=>Math.abs(p.x-me.x)<=480&&Math.abs(p.y-me.y)<=270).slice(0,96)
        .map(p=>({x:p.x,y:p.y,face:p.face===-1?-1:1,jump:p.jump,color:p.color,emote:p.emote,playing:false})),online)
      if(t%120000===0)assert.deepEqual(scene.read(t),oracle.read(t),`count=${count} every=${checkpointEvery} t=${t}`)
    }
    const frames=scene.read(660000)
    assert.equal(frames[0].at,60000)
    assert.equal(frames.length,3000)
    assert.deepEqual(frames,oracle.read(660000))
  }
})
test('Time review • a still crowd of 96 costs a small fraction of full frames for ten minutes',()=>{
  const people=walkers(95,3)
  const me={x:0,y:0,color:'#123456',face:1,jump:0,emote:''}
  const scene=recentScene({windowMs:600000})
  for(let t=0;t<600000;t+=200)scene.capture(t,me,people.map(p=>({...p,x:Math.max(-470,Math.min(470,p.x))})),true)
  const frames=scene.read(600000)
  assert.equal(frames.length,3000)
  assert.equal(frames.at(-1).actors.length,96)
  const full=JSON.stringify(frames).length
  assert.ok(scene.size()*10<full,`delta ${scene.size()} vs full ${full}`)
})
test('Time review • scrubbing a read clip is unaffected by later capture, expiry and clear',()=>{
  const scene=recentScene({windowMs:1000,checkpointEvery:3})
  const me={x:0,y:0}
  for(let t=0;t<1200;t+=200){me.x=t/10;scene.capture(t,me,[],true)}
  const clip=scene.read(1200)
  assert.deepEqual(clip.map(f=>f.actors[0].x),[20,40,60,80,100])
  for(let t=1200;t<4000;t+=200){me.x=t/10;scene.capture(t,me,[],true)}
  assert.deepEqual(clip.map(f=>f.actors[0].x),[20,40,60,80,100])
  assert.deepEqual(scene.read(4000).map(f=>f.actors[0].x),[300,320,340,360,380])
  scene.clear()
  assert.deepEqual(clip.map(f=>f.actors[0].x),[20,40,60,80,100])
  me.x=7
  scene.capture(4200,me,[],true)
  assert.deepEqual(scene.read(4200).map(f=>f.actors[0].x),[7])
})
