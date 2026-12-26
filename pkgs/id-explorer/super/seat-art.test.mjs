import {test} from 'node:test'
import assert from 'node:assert/strict'
import {art,seatedActor} from './art.mjs'
import {floor} from './floor.mjs'
import {movement} from './play.mjs'
import {connect} from './sync.mjs'
import {SuperWorld} from './world.mjs'

const read=(key,fallback)=>fallback
const {objects}=floor({read,catalog:[{id:'rally',title:'Rally'}]})
const center={x:-1130,y:3036},right={x:-1084,y:3036}
const rightSeat={...right,facing:'s'},centerSeat={...center,facing:'s'}
const origin={x:-1130,y:3062}
const chair=objects.find(o=>o.kind==='chair'&&o.x===right.x&&o.y===right.y)
const point=({x,y})=>({x,y})

test('chair position is visual only, including when choosing a non-nearest cushion',()=>{
  const p={...origin},m=movement(p,{read})
  m.sit(chair)
  assert.deepEqual(p.seat,rightSeat)
  assert.deepEqual(point(seatedActor(p,objects)),right)
  assert.deepEqual(point(p),origin)
  assert.deepEqual(point(seatedActor({...p,seat:undefined},objects)),center)
  m.step(.04,{x:1,y:0},objects)
  assert.equal(m.seat(),null)
  assert.equal(p.seat,undefined)
  assert.equal(seatedActor(p,objects),p)
  assert.ok(p.x>origin.x&&p.x<origin.x+7)
  assert.equal(p.y,origin.y)
  m.sit(chair)
  Object.assign(p,{x:0,y:0})
  assert.equal(seatedActor(p,objects).emote,'')
  m.step(.04,{x:0,y:0},objects)
  assert.equal(m.seat(),null)
})

// Capture the painted silhouette in world pixels. The still pose should
// plant two boots below the cushion, alongside the visible chair front.
function draw(avatar,actor){
  let x=0,y=0,sx=1
  const stack=[],boots=[],images=[],rects=[]
  const c={
    save(){stack.push([x,y,sx])},restore(){[x,y,sx]=stack.pop()},
    translate(dx,dy){x+=sx*dx;y+=dy},scale(k){sx*=k},
    beginPath(){},ellipse(){},fill(){},rotate(){},
    fillRect(left,top,w,h){
      rects.push(this.fillStyle)
      if(y+top+h>actor.y+3&&this.fillStyle==='#fff4d3')
        boots.push({x:x+sx*(left+w/2)-actor.x,y:y+top+h-actor.y})
    },
    drawImage(image){images.push(image)}
  }
  avatar(c,actor)
  assert.equal(stack.length,0)
  return {boots:boots.sort((a,b)=>a.x-b.x),images,rects}
}

function stub(t,key,value){
  const original=Object.getOwnPropertyDescriptor(globalThis,key)
  Object.defineProperty(globalThis,key,{value,configurable:true})
  t.after(()=>{
    if(original)Object.defineProperty(globalThis,key,original)
    else delete globalThis[key]
  })
}

test('bent knees, dangling boots and coat remain distinct with pixel and ID portrait faces',t=>{
  const face={localName:'g',hasAttribute:()=>true}
  stub(t,'DOMParser',class {parseFromString(){return {documentElement:{
    querySelector(){return {previousElementSibling:face}},replaceChildren(){},setAttribute(){}
  }}}})
  stub(t,'XMLSerializer',class {serializeToString(){return '<svg/>'}})
  stub(t,'Image',class {complete=true;naturalWidth=96})
  const identity={decodePortrait:()=>({}),portraitSVG:()=>'<svg/>'}
  for(const profiles of [null,identity]){
    const p={id:'person',color:'#104088',avatar:'p2:test',...right}
    const {avatar}=art({player:p,profiles,stage:()=>({still:true}),online:()=>true})
    const upright=draw(avatar,p)
    assert.deepEqual(upright.boots,[])
    for(const direction of [-1,1]){
      const seated=draw(avatar,{...p,face:direction,emote:'sit'})
      assert.equal(seated.boots.length,2)
      assert.ok(seated.boots[0].x< -8&&seated.boots[1].x>8)
      assert.ok(seated.boots.every(b=>b.y>6&&b.y<17))
      assert.ok(seated.rects.includes(p.color))
      assert.equal(seated.images.length,profiles?1:0)
      assert.equal(seated.images[0],upright.images[0])
    }
  }
})

test('client and room preserve chosen seat across a late join, strip invalid seats and release on stand',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const peers=[]
  const room=new SuperWorld({storage:{sql,transactionSync:fn=>fn()},getWebSockets:()=>peers})
  function serverSocket(user){
    let data={user,at:Date.now(),tokens:35}
    const ws={readyState:1,packets:[],send:s=>ws.packets.push(JSON.parse(s)),
      serializeAttachment:a=>data=structuredClone(a),deserializeAttachment:()=>structuredClone(data)}
    peers.push(ws)
    return ws
  }
  const send=(ws,msg)=>room.webSocketMessage(ws,JSON.stringify(msg))
  let socket,sync
  const restore=[],env={after:fn=>restore.push(fn)}
  t.after(()=>{try{sync?.stop()}finally{for(const reset of restore)reset()}})
  stub(env,'window',new EventTarget())
  stub(env,'location',{href:'https://hotel.example/try/super/'})
  stub(env,'navigator',{onLine:true})
  stub(env,'WebSocket',class {
    constructor(){socket=this;this.readyState=1;this.packets=[]}
    send(text){this.packets.push(JSON.parse(text))}
    close(){this.readyState=3}
  })
  const p={...origin},move=movement(p,{read})
  sync=connect({player:p,local:(k,d)=>k==='visitor.v1'?'a'.repeat(36):d,save(){},say(){}})
  await socket.onopen()
  const hi=socket.packets.shift(),player=serverSocket(null)
  sql.exec('INSERT INTO anchors VALUES(?,?,?,?,?)',hi.expected,p.x,p.y,0,Date.now())
  await send(player,hi)
  for(const packet of player.packets)socket.onmessage({data:JSON.stringify(packet)})
  move.sit(chair)
  sync.pose()
  const pose=socket.packets.pop()
  assert.deepEqual(pose.seat,rightSeat)
  assert.deepEqual(pose.points,[])
  await send(player,pose)
  const other=serverSocket('other')
  await send(other,{type:'hi',key:'b'.repeat(36)})
  const visitor=other.packets[0].people[0]
  assert.deepEqual(point(visitor),origin)
  assert.deepEqual(point(seatedActor(visitor,objects)),right)
  assert.deepEqual(sql.exec('SELECT x,y FROM anchors WHERE id=?',hi.expected).map(point),[origin])
  move.stand()
  sync.pose()
  await send(player,socket.packets.pop())
  const peer=()=>other.packets.at(-1).player
  assert.equal(peer().seat,undefined)
  assert.equal(peer().emote,'')
  await send(player,{type:'pose',points:[],emote:'sit'})
  assert.deepEqual(peer().seat,center)
  for(const seat of [null,{x:right.x+1,y:right.y},{x:730,y:936},{x:'-1084',y:right.y}]){
    await send(player,{...pose,seat})
    assert.equal(peer().seat,undefined)
    assert.equal(peer().emote,'')
  }
  await send(player,{...pose,seat:{...rightSeat,extra:'discard'},moving:true,jump:45})
  assert.deepEqual(peer().seat,rightSeat)
  assert.equal(peer().moving,false)
  assert.equal(peer().jump,0)
  const [{payload}]=sql.exec("SELECT payload FROM events WHERE kind='pose' ORDER BY seq DESC LIMIT 1")
  assert.deepEqual(JSON.parse(payload).player.seat,rightSeat)
  await send(player,{...pose,seat:{...right,facing:'bad'}})
  assert.deepEqual(peer().seat,right)
})

import {portraitTraits,portraitSVG,portraitBackSVG} from '../community/portraits.mjs'
test('Front/back sprite oracle • every species and hat has a valid eye-free back SVG and art() uses headBack when facing away',t=>{
  for(const base of portraitTraits.base){
    const traits={base,hat:'None',outfit:'Scarf',gear:'None',pose:'Smile',effect:'None',background:'Sunburst',palette:'Lagoon'}
    const back=portraitBackSVG('id-test',traits,120)
    const front=portraitSVG('id-test',traits,120)
    assert.ok(back.startsWith('<svg ')&&back.endsWith('</svg>'),`valid SVG for ${base}`)
    assert.notEqual(back,front,`back view must differ from front for ${base}`)
    assert.ok(back.includes('<g class="id-portrait-effect"></g>'),`effect anchor required for faceImage extraction (${base})`)
  }
  for(const hat of portraitTraits.hat){
    const traits={base:'Fox',hat,outfit:'Scarf',gear:'None',pose:'Smile',effect:'None',background:'Sunburst',palette:'Lagoon'}
    const back=portraitBackSVG('id-hat',traits,40)
    assert.ok(back.startsWith('<svg ')&&back.endsWith('</svg>'),`valid hat back SVG for ${hat}`)
  }
  const face={localName:'g',hasAttribute:()=>true}
  stub(t,'DOMParser',class {parseFromString(src){return {documentElement:{
    src,
    querySelector(){return {previousElementSibling:face}},replaceChildren(){},setAttribute(){}
  }}}})
  stub(t,'XMLSerializer',class {serializeToString(el){return el.src||'<svg/>'}})
  const imgs=[]
  stub(t,'Image',class {complete=true;naturalWidth=96;constructor(){imgs.push(this)}})
  const profiles={decodePortrait:()=>({base:'Fox',hat:'Wizard'}),portraitSVG:()=>'<svg>FRONT</svg>',portraitBackSVG:()=>'<svg>BACK</svg>'}
  const p={id:'fox-back',color:'#104088',avatar:'p2:test',x:550,y:1612}
  const {avatar}=art({player:p,profiles,stage:()=>({still:true}),online:()=>true})
  const frontDraw=draw(avatar,{...p,facing:'s'})
  const backSit=draw(avatar,{...p,emote:'sit',seat:{x:550,y:1612,facing:'n'}})
  const backWalk=draw(avatar,{...p,facing:'n'})
  assert.equal(frontDraw.images.length,1)
  assert.equal(backSit.images.length,1)
  assert.equal(backWalk.images.length,1)
  assert.notEqual(backSit.images[0],frontDraw.images[0],'north-facing chair must draw back image, not front image')
  assert.equal(backSit.images[0],backWalk.images[0],'north walk and north chair share the same back image')
})
