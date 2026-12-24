import {test} from 'node:test'
import assert from 'node:assert/strict'
import {choices,duration,gestures,interrupt,poseClock,speech,stickers} from './expressions.mjs'
import {drawMark,chrome} from './marks.mjs'
import {sample} from './history.mjs'
import {art} from './art.mjs'

test('Action clock • a shared beat, elapsed waves, movement cancellation and still poses',()=>{
  const frame=poseClock()
  frame('a','dance_rave',0)
  const a=frame('a','dance_rave',125), b=frame('b','dance_rave',125)
  assert.equal(a.armAngle,b.armAngle)
  assert.equal(a.bobPx,b.bobPx)
  assert.ok(a.bobPx>0)
  assert.equal(frame('b','dance_rave',125,true).bobPx,0)
  assert.equal(frame('x','__proto__',1),null)
  const start=frame('a','wave',150)
  assert.notEqual(frame('a','wave',400).armAngle,start.armAngle)
  assert.equal(interrupt('wave',true,true),false)
  assert.equal(interrupt('sleep',true,false),true)
  assert.equal(interrupt('dance_rave',false,true),true)
  assert.equal(interrupt('sit',true,true),false)
  assert.equal(duration('dance_rave'),15000)
  assert.equal(duration('sleep'),0)
  assert.equal(duration('⚽'),4000)
})

test('Gesture log • record only menu expressions and authorized trophy, never chat text',()=>{
  for(const [id] of choices){
    assert.ok(!['trophy','sit','fall','🏆'].includes(id))
    assert.equal(sample('input',{action:'gesture',value:id},{},1,0,true).emote,id)
  }
  assert.equal(sample('input',{action:'gesture',value:'unsent note'},{},1,0,true).emote,undefined)
  assert.equal(sample('chat',{action:'gesture',value:'dance'},{},1,0,true).emote,undefined)
})

test('Chat • retain three messages per actor, expire individually, evict on mute',()=>{
  const bubbles=speech()
  for(let i=0;i<4;i++)bubbles.push('visitor','hello '+i,i*100)
  assert.deepEqual(bubbles.lines('visitor',350).map(b=>b.text),['hello 3','hello 2','hello 1'])
  assert.equal(bubbles.lines('visitor',6300).length,2)
  assert.equal(bubbles.lines('visitor',6500).length,0)
  bubbles.push('visitor','new',6800)
  bubbles.delete('visitor')
  assert.deepEqual(bubbles.lines('visitor',6800),[])
})

function canvas(){
  const labels=[],dots=[],angles=[]
  let depth=0
  const c=new Proxy({
    save(){depth++},restore(){depth--;assert.ok(depth>=0)},
    fillText(t){labels.push(t)},fillRect(...args){assert.ok(args.every(Number.isFinite))},
    rotate(a){assert.ok(Number.isFinite(a));angles.push(a)},
    ellipse(x,y,r){dots.push([x,y,r])},
  },{get:(o,k)=>o[k]??(()=>{})})
  return {c,labels,dots,angles,balanced:()=>assert.equal(depth,0)}
}
test('Portrait • every action uses the existing coat, portrait fallback and arm transforms',()=>{
  const player={id:'p',x:50,y:90,color:'#203044'}
  const {avatar}=art({player,online:()=>true})
  for(const emote of gestures){
    const {c,angles,balanced}=canvas()
    avatar(c,{...player,emote})
    assert.ok(angles.length>=2)
    balanced()
  }
})

test('Stickers • reserve the occupied box and reject forged badge metadata or trophy glyphs',()=>{
  const box={x:120,top:60}
  for(const emote of stickers){
    const {c,dots,labels,balanced}=canvas()
    drawMark(c,{id:'p',emote},box,440,false)
    assert.deepEqual(labels,[emote])
    const [x,y,r]=dots[0]
    assert.equal(x,box.x)
    assert.ok(y-r>=box.top && y+r<=box.top+40)
    balanced()
  }
  const {c,labels,balanced}=canvas()
  for(const emote of ['🏆','__proto__','arcade_champion'])drawMark(c,{emote},box,0,false)
  assert.deepEqual(labels,[])
  drawMark(c,{id:'p',emote:'trophy',title:'Champion'},box,0,true)
  assert.deepEqual(labels,['🏆','Court top ten'])
  balanced()
  assert.notEqual(chrome('frost').badgeBg,chrome('parade').badgeBg)
  assert.equal(chrome('unknown'),chrome('house'))
})

test('Verified badge oracle (S5.12) • draws catalog-validated server badge ignoring forged cosmetic fields and rejects unknown/pool IDs',async()=>{
  const {ACHIEVEMENT_CATALOG,NPC_COUNT_AT_LAUNCH}=await import('./marks.mjs')
  assert.equal(NPC_COUNT_AT_LAUNCH,0)
  assert.ok(ACHIEVEMENT_CATALOG.shop_artisan)
  const box={x:120,top:60}
  const forged=canvas()
  drawMark(forged.c,{id:'p',badge:{id:'pool_master',proofId:'ach-1',title:'Evil',badgeGlyph:'X'}},box,0,true)
  assert.deepEqual(forged.labels,[])
  const ok=canvas()
  drawMark(ok.c,{id:'p',badge:{id:'shop_artisan',proofId:'ach-1',title:'Forged title',badgeGlyph:'💀'}},box,0,true)
  assert.deepEqual(ok.labels,[ACHIEVEMENT_CATALOG.shop_artisan.badgeGlyph,ACHIEVEMENT_CATALOG.shop_artisan.title])
  ok.balanced()
})
