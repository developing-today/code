import test from 'node:test'
import assert from 'node:assert/strict'
import {openRoomText,projectRoom} from './room-text.mjs'
import {floor,spawn} from './floor.mjs'
import {near} from './play.mjs'

const player=Object.freeze({x:0,y:0,id:'self'})
const base={player,room:'Reception',online:true}
const fixture=(kind,x,y,overrides={})=>Object.freeze({kind,x,y,w:20,h:20,room:base.room,...overrides})
const person=(id,extra={})=>Object.freeze({...base.player,room:base.room,id,...extra})
const visible=()=>true

test('Text projection • real reception and current X footprint, then seated, travelling and validating',()=>{
  const hotel=floor({read:(_,fallback)=>fallback,catalog:[{id:'rally',title:'Rally'}]})
  const nearby=hotel.objects.filter(o=>Math.abs(spawn.x-o.x)<o.w/2+170&&Math.abs(spawn.y-o.y)<o.h/2+170)
  const frame=Object.freeze({...base,player:spawn,nearby:Object.freeze(nearby),active:near(spawn,nearby)})
  const read=extra=>projectRoom({...frame,...extra},{roomAt:hotel.room})
  assert.equal(frame.active.kind,'desk')
  assert.match(read(),/^Reception\. Online\.\nPress X\. Reception desk\. North\./)
  assert.match(read({seated:true}),/X to stand\./)
  assert.doesNotMatch(read({seated:true}),/Press X/)
  assert.equal(read({riding:true}),'Reception. Online.\nIn transit.')
  assert.equal(read({validating:true,riding:true}),'Reception. Checking route.')
  assert.match(read({online:false}),/^Reception\. Offline\./)
  assert.equal(read({room:'Warehouse'}),'Location unavailable.')
})

test('Text projection • fixed compass, strict reach, nearest labels and permutation stability',()=>{
  const active=fixture('chair',0,-95,{activity:'chess'})
  const nearby=[active,fixture('desk',96,0),fixture('chair',100,-100),fixture('chair',-100,100),
    fixture('pool',0,180),fixture('fridge',219,180),fixture('sink',-20,0,{w:0}),
    fixture('tube',20,0,{room:'Warehouse'}),fixture('constructor',0,0)]
  const frame={...base,nearby,active}
  const expected='Reception. Online.\nPress X. Chessboard. North.\nEast. Reception desk.\nNortheast. Seat.\nSouth. Pool table.'
  assert.equal(projectRoom(frame),expected)
  assert.equal(projectRoom({...frame,nearby:nearby.toReversed()}),expected)
  assert.doesNotMatch(projectRoom({...frame,active:nearby[1]}),/Press X/)
  assert.doesNotMatch(projectRoom({...frame,active:{...active}}),/Press X/)
  assert.equal(projectRoom({...frame,player:{x:Infinity,y:1}}),'Location unavailable.')
})

test('Text projection • nearby counts require explicit permission, matching room, distinct IDs and a live frame',()=>{
  const hidden={id:'blocked',get x(){throw Error('blocked geometry read')}}
  const rows=Object.freeze([hidden,person('self'),person('visible'),person('visible'),person('out',{x:221}),
    person('bad',{x:NaN}),person('other',{room:'Den'}),person('private',{private:true}),
    person('muted',{muted:true}),person('blocked2',{blocked:true}),person('ride',{ride:{}}),
    person('hidden',{visible:false}),person(''),person('x'.repeat(97))])
  const frame=Object.freeze({...base,people:rows})
  const plain='Reception. Online.'
  assert.equal(projectRoom(frame),plain)
  assert.equal(projectRoom({...base,get people(){throw Error('unexpected read')}}),plain)
  assert.equal(projectRoom(frame,{visible:id=>id!=='blocked'}),plain+'\nOne guest nearby.')
  assert.equal(projectRoom({...frame,people:[person('a'),person('b')]},{visible}),plain+'\n2 guests nearby.')
  for(const visible of [()=>undefined,()=>1,()=>Promise.resolve(true),()=>{throw Error('no permission')}])
    assert.equal(projectRoom(frame,{visible}),plain)
  assert.equal(projectRoom({...frame,hidePeople:true},{visible}),plain)
  assert.equal(projectRoom({...frame,online:false},{visible}),'Reception. Offline.')
  assert.equal(projectRoom({...frame,people:Array(97).fill(person('a'))},{visible}),plain)
})

test('Text projection • no free text, identifiers, raw coordinates or command escapes, even at the edge of the warehouse',()=>{
  const x=2176*2147483647,y=-1792*2147483647,room='Warehouse'
  const secret='\x1b[31m<script>DO NOT SHARE</script>\n\u202e'
  const cabinet=fixture('cabinet',x-40,y,{room,label:secret,game:{title:secret},station:{x,y}})
  const frame={room,player:{x,y,id:'self',name:secret},online:true,nearby:[cabinet],active:cabinet,
    people:[{id:'never-output',name:secret,view:secret,x,y,room}],chat:[{proof:secret,text:secret}],reports:[secret]}
  const expected='Warehouse. Online.\nPress X. Game cabinet. West.\nOne guest nearby.'
  assert.equal(projectRoom(frame,{visible}),expected)
  assert.equal(projectRoom({...frame,room:secret},{visible}),'Location unavailable.')
  for(let n=0;n<=800;n++){
    const value=projectRoom(frame,{maxBytes:n,visible})
    assert.ok(Buffer.byteLength(value)<=Math.min(n,768))
    assert.ok(value===''||expected===value||expected.startsWith(value+'\n'))
  }
  for(const maxBytes of [-1,1.5,NaN,Infinity])assert.throws(()=>projectRoom(frame,{maxBytes}),RangeError)
})

test('Text projection • oversized arrays skip enumeration and deny inclusion',()=>{
  const rows=new Array(129)
  Object.defineProperty(rows,0,{get(){throw Error('inspect') }})
  assert.equal(projectRoom({...base,nearby:rows,people:rows},{visible}),'Reception. Online.')
  const fixtures=['desk','chair','table','crate','lamp','shelf','plant','cabinet','pool','music']
  const nearby=Array.from({length:128},(_,i)=>fixture(fixtures[i%fixtures.length],i+1,i))
  const value=projectRoom({...base,nearby})
  assert.equal(value.split('\n').length,7)
  assert.equal(projectRoom({...base,nearby:nearby.toReversed()}),value)
})

test('Text panel • no canvas, opt-in and fresh policy on refresh, focus returns to the summary',()=>{
  let calls=0,blocked=false,muted=false,focused
  const ownerDocument={createElement(tag){return {tag,ownerDocument,style:{},children:[],
    append(...nodes){this.children.push(...nodes)},focus(){focused=this}}}}
  const root=ownerDocument.createElement('section')
  const api={player,panel:title=>{assert.equal(title,'Read the room');return root},
    room:()=>base.room,online:()=>true,validating:()=>false,
    people:()=>{calls++;return [person('visitor')]},
    safety:{hidden:()=>blocked},local:()=>muted}
  openRoomText(api,()=>({nearby:[]}))
  const [output,refresh,label]=root.children,box=label.children[0]
  assert.equal(calls,0)
  assert.equal(focused,output)
  assert.equal(box.checked,false)
  box.checked=true
  box.onchange()
  assert.match(output.textContent,/One guest/)
  blocked=true
  refresh.onclick()
  assert.equal(output.textContent,'Reception. Online.')
  blocked=false
  muted=true
  refresh.onclick()
  assert.equal(output.textContent,'Reception. Online.')
  assert.equal(calls,3)
  assert.equal(focused,output)
})
